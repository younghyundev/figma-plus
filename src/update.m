#import "strip.h"
#import "alerts.h"

extern int fp_compare_release(const char *, const char *, const char *);
extern void fp_reload_all(void);

static NSString *const feed=@"https://gist.githubusercontent.com/younghyundev/dccabcf435a9e483e03e26d148132b39/raw/latest.json";
static NSString *const releases=@"https://github.com/younghyundev/figma-webview/releases";
static NSString *current;
static NSDictionary *available;
static NSHashTable<FPStrip *> *strips;
static BOOL busy, offline;
static NSMenuItem *checkItem;

static NSString *text(NSString *en, NSString *ko) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"] ? ko : en;
}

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
    if (status==1 && result) *result=json;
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

@interface FPUpdates : NSObject
@end
@implementation FPUpdates
+ (void)show:(id)sender {
    NSDictionary *release=available;
    if (!release) return;
    NSString *detail=text(@"figma-plus %@ is available. You’re using version %@. Download and install the DMG from the release page.",
        @"figma-plus %@ 버전을 사용할 수 있습니다. 지금 버전은 %@입니다. 릴리즈 페이지에서 DMG를 받아 설치하세요.");
    if (dialog(1,text(@"Update Available",@"업데이트 이용 가능"),
        [NSString stringWithFormat:detail,release[@"version"],current],
        text(@"Open download page",@"다운로드 페이지 열기"),text(@"Not now",@"나중에")).runModal==NSAlertFirstButtonReturn)
        [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:release[@"url"]]];
}

+ (void)finish:(NSData *)data error:(NSString *)error manual:(BOOL)manual {
    NSDictionary *release=nil;
    int status=error ? -1 : parse(data,current,&release);
    if (status>=0) {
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
        if (dialog(0,text(@"No Update Available",@"사용 가능한 업데이트 없음"),
            text(@"You are already using the latest version of figma-plus.\n\nMissing a new feature? Try reloading your tabs and check again.",
                 @"이미 최신 버전의 figma-plus 앱을 사용하고 있습니다.\n\n새로운 기능이 필요하세요? 탭을 다시 로드하여 확인해 보세요."),
            ok,text(@"Reload All Tabs",@"모든 탭 다시 불러오기")).runModal==NSAlertSecondButtonReturn) fp_reload_all();
    } else {
        NSString *reason=error ?: text(@"Invalid update information.",@"업데이트 정보의 형식이 올바르지 않습니다.");
        NSString *message=text(@"figma-plus could not check for updates.",@"figma-plus 업데이트를 확인하지 못했습니다.");
        if (dialog(0,text(@"Update Error",@"업데이트 오류"),
            [NSString stringWithFormat:@"%@\n\n%@",message,reason],ok,
            text(@"Download update manually",@"수동으로 업데이트 다운로드")).runModal==NSAlertSecondButtonReturn)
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
    NSString *json=@"{\"version\":\"99999.0.0\",\"url\":\"https://github.com/younghyundev/figma-webview/releases/tag/v99999.0.0\"}";
    [FPUpdates finish:[json dataUsingEncoding:NSUTF8StringEncoding] error:nil manual:NO];
    for (FPStrip *strip in strips.allObjects) {
        [strip layoutSubtreeIfNeeded];
        if (strip.updateButton.hidden) return 24;
        if (!strip.updateButton.toolTip.length) return 25;
        if (NSIsEmptyRect(strip.updateButton.frame)) return 26;
    }
    return 0;
}
