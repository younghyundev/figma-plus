#import "strip.h"
#import "alerts.h"
#import "self_update.h"
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

extern int fp_compare_release(const char *, const char *, const char *);
extern void fp_reload_all(void);

static NSString *const feed=@"https://gist.githubusercontent.com/younghyundev/dccabcf435a9e483e03e26d148132b39/raw/latest.json";
static NSString *const releases=@"https://github.com/younghyundev/figma-webview/releases";
static NSString *current;
static NSDictionary *available;
static NSHashTable<FPStrip *> *strips;
static BOOL busy, offline;
static NSMenuItem *checkItem;
extern void fp_install_notifications(NSMenu *, BOOL);
extern BOOL fp_notifications_smoke(NSMenu *);

#define text fp_update_text

static BOOL validString(id value) {
    return [value isKindOfClass:NSString.class] && [value length] &&
        [value rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location==NSNotFound;
}

static int parse(NSData *data, NSString *installed, NSDictionary **result) {
    id json=data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    if (![json isKindOfClass:NSDictionary.class]) return -1;
    NSString *version=json[@"version"], *link=json[@"url"];
    if (!validString(version) || !validString(link) || ![NSURL URLWithString:link]) return -1;
    int status=fp_compare_release(installed.UTF8String, version.UTF8String, link.UTF8String);
    if (status==1 && result) {
        NSMutableDictionary *release=[json mutableCopy];
        if (!fp_valid_hash(json[@"sha256"])) [release removeObjectForKey:@"sha256"];
        *result=release;
    }
    return status;
}

int fp_validate_json(const void *bytes, size_t length) {
    @autoreleasepool {
        return parse([NSData dataWithBytes:bytes length:length], @"1.9.9", NULL);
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

@interface FPUpdates : NSObject
+ (void)download:(NSDictionary *)release;
@end
@implementation FPUpdates
+ (void)offer:(NSURL *)image release:(NSDictionary *)release {
    if (fp_install_pending() || ![available isEqual:release]) return;
    if (fp_install_location_error()) { [self download:release]; return; }
    fp_stop_watch();
    if (manualResult(installDialog(release[@"version"]))!=NSAlertFirstButtonReturn) return;
    fp_prepare_install(image,release,^(NSString *problem){
        NSAlert *error=[NSAlert new];
        error.messageText=text(@"Update Error",@"업데이트 오류");
        error.informativeText=problem;
        [error runModal];
        [self download:release];
    });
}

+ (void)show:(id)sender {
    NSDictionary *release=available;
    if (!release || fp_install_pending()) return;
    if (!release[@"sha256"]) { [self download:release]; return; }
    fp_find_image(release,NO,^(NSURL *image){
        if (image) [self offer:image release:release];
        else [self download:release];
    });
}

+ (void)download:(NSDictionary *)release {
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
            fp_find_image(release,YES,^(NSURL *image){ [self offer:image release:release]; });
    } else if (answer==NSAlertThirdButtonReturn) {
        NSOpenPanel *panel=NSOpenPanel.openPanel;
        UTType *type=[UTType typeWithFilenameExtension:@"dmg"];
        if (type) panel.allowedContentTypes=@[type];
        if (panel.runModal==NSModalResponseOK && [panel.URL.pathExtension.lowercaseString isEqual:@"dmg"])
            [self offer:panel.URL release:release];
    }
}

+ (void)finish:(NSData *)data error:(NSString *)error manual:(BOOL)manual {
    NSDictionary *release=nil;
    int status=error ? -1 : parse(data,current,&release);
    if (status>=0) {
        fp_watch_release_changed(available,release);
        available=release;
        for (FPStrip *strip in strips.allObjects) {
            strip.updateButton.hidden=!available;
            strip.needsLayout=YES;
        }
    }
    if (!manual) return;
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
    if (busy || offline) return;
    busy=YES;
    BOOL manual=sender==checkItem;
    NSURLSessionConfiguration *config=NSURLSessionConfiguration.ephemeralSessionConfiguration;
    config.HTTPCookieStorage=nil;
    config.HTTPShouldSetCookies=NO;
    config.URLCredentialStorage=nil;
    config.URLCache=nil;
    config.HTTPAdditionalHeaders=@{@"User-Agent":@"figma-plus"};
    config.requestCachePolicy=NSURLRequestReloadIgnoringLocalCacheData;
    config.timeoutIntervalForRequest=15;
    config.timeoutIntervalForResource=15;
    NSURLSession *session=[NSURLSession sessionWithConfiguration:config];
    [[session dataTaskWithURL:[NSURL URLWithString:feed] completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
        NSInteger code=[(NSHTTPURLResponse *)response statusCode];
        NSString *reason=error.localizedDescription;
        if (!reason && code!=200) reason=[NSString stringWithFormat:@"HTTP %ld",(long)code];
        dispatch_async(dispatch_get_main_queue(),^{
            [self finish:data error:reason manual:manual];
            busy=NO;
        });
    }] resume];
    [session finishTasksAndInvalidate];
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
        dispatch_async(dispatch_get_main_queue(),^{ [FPUpdates check:nil]; });
        [NSTimer scheduledTimerWithTimeInterval:10800 repeats:YES block:^(NSTimer *timer){ (void)timer; [FPUpdates check:nil]; }];
    }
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
    NSString *json=@"{\"version\":\"99999.0.0\",\"url\":\"https://github.com/younghyundev/figma-webview/releases/tag/v99999.0.0\"}";
    FPAlert *install=installDialog(@"99999.0.0");
    if (install.window.defaultButtonCell!=install.buttons[0].cell ||
        ![install.buttons[0].keyEquivalent isEqual:@"\r"] || install.smokeEscape!=install.buttons[1] ||
        ![install.buttons[1].keyEquivalent isEqual:@"\033"]) return 27;
    NSString *hash=[@"" stringByPaddingToLength:64 withString:@"a" startingAtIndex:0];
    for (NSString *value in @[@"", @"bad", hash]) {
        NSString *sample=value.length ? [json stringByReplacingOccurrencesOfString:@"}" withString:
            [NSString stringWithFormat:@",\"sha256\":\"%@\"}",value]] : json;
        NSDictionary *parsed=nil;
        if (parse([sample dataUsingEncoding:NSUTF8StringEncoding],@"1.0.0",&parsed)!=1 ||
            (value==hash ? ![parsed[@"sha256"] isEqual:hash] : parsed[@"sha256"]!=nil)) return 28;
    }
    [FPUpdates finish:[json dataUsingEncoding:NSUTF8StringEncoding] error:nil manual:NO];
    for (FPStrip *strip in strips.allObjects) {
        [strip layoutSubtreeIfNeeded];
        if (strip.updateButton.hidden) return 24;
        if (!strip.updateButton.toolTip.length) return 25;
        if (NSIsEmptyRect(strip.updateButton.frame)) return 26;
    }
    return 0;
}
