#import "strip.h"
#import "alerts.h"
#import "self_update.h"
#import "update_download.h"
#import <Security/Security.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

extern int fp_compare_release(const char *, const char *, const char *);
extern void fp_reload_all(void);
extern int fp_quit_in_progress(void);

static NSURL *cached, *found;
static NSDictionary *foundRelease;
static BOOL downloading, showingProgress;
static void (^showAfterProgress)(void);
static NSString *const releases=@"https://github.com/younghyundev/figma-plus/releases";
static NSString *current;
static NSDictionary *available;
static NSHashTable<FPStrip *> *strips;
static BOOL busy, offline;
// A completion that is not the latest request of its kind is ignored.
static NSUInteger feedGeneration, fetchGeneration;
static NSMenuItem *checkItem;
extern void fp_install_notifications(NSMenu *, BOOL);
extern BOOL fp_notifications_smoke(NSMenu *);

#define text fp_update_text

static BOOL validString(id value) {
    return [value isKindOfClass:NSString.class] && [value length] &&
        [value rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location==NSNotFound;
}

// Only a signed feed keeps the checksum and DMG URL that allow installing in
// the app. Otherwise the release page is the only way to update, and it must
// be the tag page of that version, signed or not.
// tag is the release that latest/download/latest.json redirected to. A feed
// copied into another release is rejected. nil skips the check (tests only).
static int parse(NSData *data, NSString *installed, NSDictionary **result, NSArray<NSData *> *keys, NSString *tag) {
    id json=data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    if (![json isKindOfClass:NSDictionary.class]) return -1;
    NSString *version=json[@"version"], *link=json[@"url"];
    if (!validString(version) || !validString(link) || ![NSURL URLWithString:link]) return -1;
    if (![link isEqual:[NSString stringWithFormat:@"%@/tag/v%@",releases,version]]) return -1;
    if (tag && ![tag isEqual:version]) return -1;
    int status=fp_compare_release(installed.UTF8String, version.UTF8String, link.UTF8String);
    if (status==1 && result) {
        NSMutableDictionary *release=[json mutableCopy];
        if (!(keys ? fp_release_signed_by(json,keys) : fp_release_signed(json)))
            [release removeObjectsForKeys:@[@"sha256",@"dmg",@"signature"]];
        *result=[release copy];
    }
    return status;
}

// Tests pass a P-256 X9.63 key; NULL uses the built-in update keys.
int fp_validate_json(const void *bytes, size_t length, const void *key, size_t keyLength) {
    @autoreleasepool {
        NSDictionary *release=nil;
        NSArray *keys=key ? @[[NSData dataWithBytes:key length:keyLength]] : nil;
        int status=parse([NSData dataWithBytes:bytes length:length], @"1.9.9", &release, keys, nil);
        return release[@"dmg"] ? 2 : status;
    }
}

static FPAlert *dialog(NSInteger dismiss, NSString *title, NSString *body, NSString *first, NSString *second) {
    FPAlert *alert=[FPAlert new];
    alert.icon=NSApp.applicationIconImage;
    alert.messageText=title;
    alert.informativeText=body;
    [alert addButtonWithTitle:first];
    [alert addButtonWithTitle:second];
    alert.window.defaultButtonCell=alert.buttons[0].cell;
    alert.dismissIndex=dismiss;
    if (dismiss) alert.buttons[dismiss].keyEquivalent=@"\033";
    return alert;
}

static FPAlert *installDialog(NSString *version) {
    return dialog(1,text(@"Install and Restart",@"설치하고 다시 시작"),
        [NSString stringWithFormat:text(@"Install figma-plus %@ and restart?",@"figma-plus %@ 버전을 설치하고 다시 시작할까요?"),version],
        text(@"Install and Restart",@"설치하고 다시 시작"),text(@"Later",@"나중에"));
}

static NSInteger manualResult(FPAlert *alert) {
    fp_show_copies(alert);
    return alert.runModal;
}

static void progress(NSString *message) {
    NSAlert *alert=[NSAlert new];
    alert.messageText=text(@"Update",@"업데이트");
    alert.informativeText=message;
    showingProgress=YES;
    [alert runModal];
    showingProgress=NO;
    if (showAfterProgress) {
        void (^show)(void)=showAfterProgress;
        showAfterProgress=nil;
        show();
    }
}

static void showButtons(void) {
    for (FPStrip *strip in strips.allObjects) {
        strip.updateButton.hidden=!available;
        strip.needsLayout=YES;
    }
}

// A Downloads watch belongs to a version. Keep it while that version stays
// available, including while its DMG is downloaded again.
static void displayRelease(NSDictionary *release, NSURL *image) {
    fp_watch_release_changed(available,release);
    available=release;
    cached=image;
    showButtons();
}

static BOOL sameRelease(NSDictionary *a, NSDictionary *b) {
    return a && [a[@"version"] isEqual:b[@"version"]] && [a[@"sha256"] isEqual:b[@"sha256"]];
}

// The newest signed release this app has seen. An older feed afterwards is a
// replay that would freeze updates or offer a superseded version, so it is
// ignored. Stored in the app's defaults so it survives restarts and cache
// cleanup; smoke tests keep it in memory.
static NSString *const highestKey=@"FPUpdateHighestSignedVersion";
static id highestStore(void) {
    static NSMutableDictionary *memory;
    if (!offline) return FP_UPDATE_DEFAULTS;
    if (!memory) memory=[NSMutableDictionary dictionary];
    return memory;
}

static BOOL superseded(NSString *version) {
    id seen=[highestStore() objectForKey:highestKey];
    return validString(seen) && [version compare:seen options:NSNumericSearch]==NSOrderedAscending;
}

static void rememberSigned(NSDictionary *release) {
    id seen=[highestStore() objectForKey:highestKey];
    if (!validString(seen) || [release[@"version"] compare:seen options:NSNumericSearch]==NSOrderedDescending)
        [highestStore() setObject:release[@"version"] forKey:highestKey];
}

static BOOL regularFile(NSURL *url) {
    return [[NSFileManager.defaultManager attributesOfItemAtPath:url.path error:nil].fileType isEqual:NSFileTypeRegular];
}

// While a quit is being decided, update dialogs wait. If the quit is
// canceled, the latest one appears; if the app exits, none does.
static void (^afterQuit)(void);
static NSTimer *quitWatch;
static BOOL deferDuringQuit(void (^action)(void)) {
    if (!fp_quit_in_progress()) return NO;
    afterQuit=[action copy];
    if (!quitWatch) {
        quitWatch=[NSTimer timerWithTimeInterval:0.5 repeats:YES block:^(NSTimer *timer){
            if (fp_quit_in_progress()) return;
            [timer invalidate];
            quitWatch=nil;
            void (^run)(void)=afterQuit;
            afterQuit=nil;
            if (run) run();
        }];
        [NSRunLoop.mainRunLoop addTimer:quitWatch forMode:NSRunLoopCommonModes];
    }
    return YES;
}

// Reports work in progress instead of starting more. Silent during a quit.
static BOOL inProgress(void) {
    if (showingProgress) return YES;
    if (fp_quit_in_progress()) return YES;
    if (fp_install_pending()) progress(fp_install_progress());
    else if (busy) progress(text(@"Checking for updates.",@"업데이트를 확인하고 있습니다."));
    else if (downloading) progress(text(@"Downloading and verifying the update.",@"업데이트를 다운로드하고 확인하고 있습니다."));
    else return NO;
    return YES;
}

@interface FPUpdates : NSObject
+ (void)download:(NSDictionary *)release;
+ (void)show:(id)sender;
+ (void)fetch:(NSDictionary *)release manual:(BOOL)manual;
+ (void)found:(NSURL *)image release:(NSDictionary *)release;
+ (void)report:(int)status error:(NSString *)error;
@end
@implementation FPUpdates
// The Downloads watch found a DMG. While the same version is checked or
// downloaded, keep watching and remember the file until that finishes.
+ (void)found:(NSURL *)image release:(NSDictionary *)release {
    if (downloading && sameRelease(available,release)) {
        found=image;
        foundRelease=release;
        return;
    }
    [self offer:image release:release];
}

+ (void)offer:(NSURL *)image release:(NSDictionary *)release {
    if (deferDuringQuit(^{ [self offer:image release:release]; })) return;
    fp_stop_watch();
    if (inProgress()) return;
    if (![available isEqual:release]) { [self show:nil]; return; }
    if (fp_install_location_error()) { [self download:release]; return; }
    NSURL *original=cached;
    if (manualResult(installDialog(release[@"version"]))!=NSAlertFirstButtonReturn) return;
    if (inProgress()) return;
    if (![available isEqual:release] || (original!=cached && ![original isEqual:cached])) {
        [self show:nil];
        return;
    }
    // The cache can be cleared while the question is open. Download it again.
    if ([image isEqual:cached] && !regularFile(image)) {
        [self fetch:release manual:YES];
        return;
    }
    fp_prepare_install(image,release,^(NSString *problem){
        if ([cached isEqual:image]) cached=nil;
        NSAlert *error=[NSAlert new];
        error.messageText=text(@"Update Error",@"업데이트 오류");
        error.informativeText=problem;
        [error runModal];
        [self download:release];
    });
}

+ (void)show:(id)sender {
    if (deferDuringQuit(^{ [self show:sender]; })) return;
    NSDictionary *release=available;
    if (inProgress()) return;
    if (!release) { [self check:checkItem]; return; }
    // Check the remembered file and checksum again before offering it.
    if (cached) { [self fetch:release manual:YES]; return; }
    if (!release[@"sha256"]) { [self download:release]; return; }
    fp_find_image(release,NO,^(NSURL *image){
        if (image) [self offer:image release:release];
        else [self download:release];
    });
}

+ (void)download:(NSDictionary *)release {
    if (deferDuringQuit(^{ [self download:release]; })) return;
    NSString *detail=text(@"figma-plus %@ is available. You’re using version %@. Download and install the DMG from the release page.",
        @"figma-plus %@ 버전을 사용할 수 있습니다. 지금 버전은 %@입니다. 릴리즈 페이지에서 DMG를 받아 설치하세요.");
    FPAlert *alert=dialog(1,text(@"Update Available",@"업데이트 이용 가능"),
        [NSString stringWithFormat:detail,release[@"version"],current],
        text(@"Open download page",@"다운로드 페이지 열기"),text(@"Not now",@"나중에"));
    NSString *reason=fp_install_location_error();
    if (reason) alert.informativeText=[alert.informativeText stringByAppendingFormat:@"\n\n%@",reason];
    else if (release[@"sha256"]) [alert addButtonWithTitle:text(@"Choose DMG…",@"DMG 선택…")];
    NSInteger answer=manualResult(alert);
    if (answer==NSAlertFirstButtonReturn) {
        if ([NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:release[@"url"]]] && !reason && release[@"sha256"])
            fp_find_image(release,YES,^(NSURL *image){ [self found:image release:release]; });
    } else if (answer==NSAlertThirdButtonReturn) {
        NSOpenPanel *panel=NSOpenPanel.openPanel;
        UTType *type=[UTType typeWithFilenameExtension:@"dmg"];
        if (type) panel.allowedContentTypes=@[type];
        if (panel.runModal==NSModalResponseOK && [panel.URL.pathExtension.lowercaseString isEqual:@"dmg"])
            [self offer:panel.URL release:release];
    }
}

// Verifies the cached DMG, or downloads it, before the button offers it. The
// button stays visible while an offered release is only checked again.
+ (void)fetch:(NSDictionary *)release manual:(BOOL)manual {
    if (!sameRelease(available,release)) {
        fp_watch_release_changed(available,release);
        available=nil;
        cached=nil;
        showButtons();
    }
    downloading=YES;
    NSUInteger generation=++fetchGeneration;
    NSTimer *notice=manual ? [NSTimer scheduledTimerWithTimeInterval:0.5 repeats:NO
        block:^(__unused NSTimer *timer){ inProgress(); }] : nil;
    fp_fetch_image(release,^(NSURL *image){
        [notice invalidate];
        // A newer request owns the state, and a release below the newest
        // signed one seen must not come back.
        if (generation!=fetchGeneration) return;
        downloading=NO;
        if (superseded(release[@"version"])) return;
        displayRelease(release,image);
        NSURL *download=[foundRelease[@"version"] isEqual:release[@"version"]] ? found : nil;
        found=nil;
        foundRelease=nil;
        if (!manual && !download) return;
        NSURL *choice=image ?: download;
        void (^next)(void)=^{
            if (choice) [self offer:choice release:release];
            else [self show:nil];
        };
        if (showingProgress) showAfterProgress=next;
        else next();
    });
}

+ (void)finish:(NSData *)data tag:(NSString *)tag error:(NSString *)error manual:(BOOL)manual {
    // Never start a second download or touch the release under an install.
    if (downloading || fp_install_pending()) {
        if (manual) inProgress();
        return;
    }
    NSDictionary *release=nil;
    int status=error ? -1 : parse(data,current,&release,nil,tag ?: @"");
    id json=status>=0 ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    if (json && superseded(json[@"version"])) {
        status=-1;
        release=nil;
    }
    if (release[@"signature"]) rememberSigned(release);
    // An unsigned feed never replaces a verified, signed update.
    if (status==1 && !release[@"signature"] && available[@"signature"]) {
        if (manual) [self show:nil];
        return;
    }
    if (status==1 && release[@"dmg"]) {
        [self fetch:release manual:manual];
        return;
    }
    if (status>=0) displayRelease(release,nil);
    if (manual) [self report:status error:error];
}

+ (void)report:(int)status error:(NSString *)error {
    if (deferDuringQuit(^{ [self report:status error:error]; })) return;
    NSString *ok=text(@"OK",@"확인");
    if (status==1) {
        [self show:nil];
    } else if (status==0) {
        if (manualResult(dialog(0,text(@"No Update Available",@"사용 가능한 업데이트 없음"),
            text(@"You are already using the latest version of figma-plus.\n\nMissing a new feature? Try reloading your tabs and check again.",
                 @"이미 최신 버전의 figma-plus 앱을 사용하고 있습니다.\n\n새로운 기능이 필요하세요? 탭을 다시 로드하여 확인해 보세요."),
            ok,text(@"Reload All Tabs",@"모든 탭 다시 불러오기")))==NSAlertSecondButtonReturn) fp_reload_all();
    } else {
        NSString *reason=error ?: text(@"Invalid update information.",@"업데이트 정보의 형식이 올바르지 않습니다.");
        NSString *message=text(@"figma-plus could not check for updates.",@"figma-plus 업데이트를 확인하지 못했습니다.");
        if (manualResult(dialog(0,text(@"Update Error",@"업데이트 오류"),
            [NSString stringWithFormat:@"%@\n\n%@",message,reason],ok,
            text(@"Download update manually",@"수동으로 업데이트 다운로드")))==NSAlertSecondButtonReturn)
            [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:releases]];
    }
}

+ (void)check:(id)sender {
    BOOL manual=sender && sender==checkItem;
    if (offline) return;
    if (manual && deferDuringQuit(^{ [self check:sender]; })) return;
    if (manual && inProgress()) return;
    if (busy || downloading || fp_install_pending()) return;
    busy=YES;
    NSUInteger generation=++feedGeneration;
    fp_fetch_feed(^(NSData *data,NSString *tag,NSString *problem){
        if (generation!=feedGeneration) return;
        busy=NO;
        [self finish:data tag:tag error:problem manual:manual];
    });
}
@end

void fp_register_strip(FPStrip *strip) {
    if (!strips) strips=[NSHashTable weakObjectsHashTable];
    [strips addObject:strip];
    FPStripButton *button=[FPStripButton buttonWithTitle:text(@"Update",@"업데이트") target:FPUpdates.class action:@selector(show:)];
    button.strip=strip;
    button.toolTip=text(@"Update available",@"업데이트 이용 가능");
    button.hidden=!available;
    strip.updateButton=button;
    [strip addSubview:button];
}

void fp_install_updates(const char *version, BOOL isolated) {
    offline=isolated;
    current=[NSString stringWithUTF8String:version];
    NSMenu *app=NSApp.mainMenu.itemArray.firstObject.submenu;
    checkItem=[app insertItemWithTitle:text(@"Check for Updates…",@"업데이트 확인")
        action:@selector(check:) keyEquivalent:@"" atIndex:1];
    checkItem.target=FPUpdates.class;
    if (![app itemAtIndex:2].separatorItem) [app insertItem:NSMenuItem.separatorItem atIndex:2];
    fp_install_notifications(app,isolated);
    if (!offline) {
        NSString *failure=fp_take_install_failure();
        if (failure) dispatch_async(dispatch_get_main_queue(),^{
            NSAlert *alert=[NSAlert new];
            alert.messageText=text(@"Update Error",@"업데이트 오류");
            alert.informativeText=[NSString stringWithFormat:text(
                @"figma-plus couldn’t install the update when it quit. The previous version is still installed.\n\n%@",
                @"figma-plus가 종료하면서 업데이트를 설치하지 못했습니다. 이전 버전이 그대로 설치되어 있습니다.\n\n%@"),failure];
            [alert runModal];
        });
        fp_clean_updates(current);
        dispatch_async(dispatch_get_main_queue(),^{ [FPUpdates check:nil]; });
        [NSTimer scheduledTimerWithTimeInterval:10800 repeats:YES block:^(NSTimer *timer){ (void)timer; [FPUpdates check:nil]; }];
    }
}

// Round-trip a throwaway key through the shipped Security framework calls.
static BOOL smokeSignature(NSDictionary *release) {
    NSDictionary *spec=@{(id)kSecAttrKeyType:(id)kSecAttrKeyTypeECSECPrimeRandom,(id)kSecAttrKeySizeInBits:@256};
    SecKeyRef key=SecKeyCreateRandomKey((__bridge CFDictionaryRef)spec,NULL);
    SecKeyRef pub=key ? SecKeyCopyPublicKey(key) : NULL;
    NSData *point=pub ? CFBridgingRelease(SecKeyCopyExternalRepresentation(pub,NULL)) : nil;
    NSData *signature=key ? CFBridgingRelease(SecKeyCreateSignature(key,kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
        (__bridge CFDataRef)fp_release_message(release),NULL)) : nil;
    if (key) CFRelease(key);
    if (pub) CFRelease(pub);
    if (!point || !signature) return NO;
    NSMutableDictionary *signed_=[release mutableCopy];
    signed_[@"signature"]=[signature base64EncodedStringWithOptions:0];
    NSMutableDictionary *tampered=[signed_ mutableCopy];
    tampered[@"sha256"]=[@"" stringByPaddingToLength:64 withString:@"b" startingAtIndex:0];
    return fp_release_signed_by(signed_,@[point]) && !fp_release_signed_by(tampered,@[point]) &&
        !fp_release_signed(signed_);
}

int fp_smoke_updates(void) {
    for (NSInteger i=0;i<2;i++) {
        FPAlert *alert=dialog(i,@"Test",@"",@"OK",@"Later");
        if ([alert smokeEscape]!=alert.buttons[i]) return i ? 14 : 11;
        if (alert.window.defaultButtonCell!=alert.buttons[0].cell) return i ? 15 : 12;
        if (![alert.buttons[0].keyEquivalent isEqual:@"\r"]) return i ? 16 : 13;
        if (i && ![alert.buttons[1].keyEquivalent isEqual:@"\033"]) return 17;
    }
    NSMenu *app=NSApp.mainMenu.itemArray.firstObject.submenu;
    if (!offline) return 18;
    if (app.numberOfItems<3) return 19;
    if (!checkItem || [app itemAtIndex:1]!=checkItem) return 20;
    if (![app itemAtIndex:2].separatorItem) return 21;
    if (checkItem.keyEquivalent.length) return 22;
    if (!strips.count) return 23;
    if (!fp_notifications_smoke(app)) return 55;
    NSString *json=@"{\"version\":\"99999.0.0\",\"url\":\"https://github.com/younghyundev/figma-plus/releases/tag/v99999.0.0\"}";
    FPAlert *install=installDialog(@"99999.0.0");
    if (install.window.defaultButtonCell!=install.buttons[0].cell ||
        ![install.buttons[0].keyEquivalent isEqual:@"\r"] || install.smokeEscape!=install.buttons[1] ||
        ![install.buttons[1].keyEquivalent isEqual:@"\033"]) return 27;
    NSString *hash=[@"" stringByPaddingToLength:64 withString:@"a" startingAtIndex:0];
    NSString *dmg=@"https://github.com/younghyundev/figma-plus/releases/download/v99999.0.0/figma-plus-99999.0.0-universal.dmg";
    for (NSString *value in @[@"", @"bad", hash]) {
        NSString *sample=value.length ? [json stringByReplacingOccurrencesOfString:@"}" withString:
            [NSString stringWithFormat:@",\"sha256\":\"%@\",\"dmg\":\"%@\",\"signature\":\"MAYCAQECAQE=\"}",value,dmg]] : json;
        NSDictionary *parsed=nil;
        // Without a valid signature, nothing may enable an in-app install.
        if (parse([sample dataUsingEncoding:NSUTF8StringEncoding],@"1.0.0",&parsed,nil,@"99999.0.0")!=1 ||
            parsed[@"sha256"] || parsed[@"dmg"] || parsed[@"signature"]) return 28;
    }
    if (!fp_update_keys_ok()) return 56;
    if (parse([json dataUsingEncoding:NSUTF8StringEncoding],@"1.0.0",nil,nil,@"99999.0.1")!=-1) return 28;
    if (!smokeSignature(@{@"version":@"99999.0.0",@"sha256":hash,@"dmg":dmg,
                          @"url":@"https://github.com/younghyundev/figma-plus/releases/tag/v99999.0.0"})) return 57;
    [FPUpdates finish:[json dataUsingEncoding:NSUTF8StringEncoding] tag:@"99999.0.0" error:nil manual:NO];
    for (FPStrip *strip in strips.allObjects) {
        [strip layoutSubtreeIfNeeded];
        if (strip.updateButton.hidden) return 24;
        if (!strip.updateButton.toolTip.length) return 25;
        if (NSIsEmptyRect(strip.updateButton.frame)) return 26;
    }
    return 0;
}
