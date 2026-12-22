#import "self_update.h"
#import <WebKit/WebKit.h>
#import <UserNotifications/UserNotifications.h>

extern bool fp_notify_enabled(void);
extern void fp_notify_save(bool);
extern bool fp_notify_regular(void);
extern bool fp_notify_display(const char *, const char *, const char *, bool, uintptr_t, bool, bool, bool);
extern bool fp_notify_link(const char *, bool);
extern const char *fp_notify_script(void);

#define text fp_update_text
static NSString *const page=@"https://www.figma.com/robots.txt";
static NSMenuItem *toggle, *line;
static NSDictionary *labels;
static NSString *ramSession;
extern void fp_ram_open(const char *, bool);
static NSString *const ramCategory=@"figma-plus.ram";
static NSString *const ramSleep=@"figma-plus.ram.sleep";
static NSSet<UNNotificationCategory *> *categories;

static BOOL ramWarning(NSDictionary *info) {
    return [info[@"kind"] isEqual:@"ram"];
}

typedef NS_ENUM(NSInteger, FPResponse) { Ignore, OpenLink, OpenTab, SleepTab };

static FPResponse responseFor(NSDictionary *info, NSString *action, NSString *session) {
    BOOL click=[action isEqual:UNNotificationDefaultActionIdentifier];
    if (!ramWarning(info)) return click ? OpenLink : Ignore;
    if (![session isEqual:info[@"session"]]) return Ignore;
    if ([action isEqual:ramSleep]) return SleepTab;
    return click ? OpenTab : Ignore;
}

bool fp_check_notification_kinds(void) {
    NSDictionary *ram=@{@"kind":@"ram",@"tab":@"tab-1",@"session":@"current"};
    NSDictionary *link=@{@"openUrl":@"https://www.figma.com/"};
    NSString *click=UNNotificationDefaultActionIdentifier;
    return responseFor(ram,click,@"current")==OpenTab &&
        responseFor(ram,@"figma-plus.ram.sleep",@"current")==SleepTab &&
        responseFor(ram,UNNotificationDismissActionIdentifier,@"current")==Ignore &&
        responseFor(ram,click,@"old")==Ignore && responseFor(ram,ramSleep,@"old")==Ignore &&
        responseFor(link,click,@"current")==OpenLink && responseFor(link,ramSleep,@"current")==Ignore &&
        !ramWarning(@{});
}

// A notice about one tab: clicking selects it and Sleep starts deep sleep.
static UNMutableNotificationContent *tabNotice(NSString *title,NSString *body,NSString *key,NSString *session) {
    UNMutableNotificationContent *content=[UNMutableNotificationContent new];
    content.categoryIdentifier=ramCategory;
    content.title=title;
    content.body=body;
    content.userInfo=@{@"kind":@"ram",@"tab":key,@"session":session};
    return content;
}

static NSString *pressureBody(NSString *name,double gib) {
    return [NSString stringWithFormat:text(@"%@ is using the most RAM: %.2f GiB.",@"%@ · RAM %.2f GiB로 가장 많이 사용 중"),name,gib];
}

bool fp_check_pressure_notice(void) {
    UNMutableNotificationContent *content=tabNotice(text(@"Low Memory",@"메모리 부족"),pressureBody(@"Doc",3.5),@"tab-1",@"current");
    return [content.categoryIdentifier isEqual:ramCategory] &&
        [content.body isEqual:text(@"Doc is using the most RAM: 3.50 GiB.",@"Doc · RAM 3.50 GiB로 가장 많이 사용 중")] &&
        responseFor(content.userInfo,ramSleep,@"current")==SleepTab &&
        responseFor(content.userInfo,UNNotificationDefaultActionIdentifier,@"current")==OpenTab &&
        responseFor(content.userInfo,ramSleep,@"old")==Ignore;
}

void fp_ram_notify(const char *key,const char *name,double gib) {
    if (!ramSession) return;
    UNMutableNotificationContent *content=tabNotice(text(@"RAM Warning",@"RAM 경고"),
        [NSString stringWithFormat:text(@"%@ is using %.2f GiB of RAM.",@"%@ · RAM %.2f GiB 사용 중"),@(name),gib],
        @(key),ramSession);
    UNUserNotificationCenter *center=UNUserNotificationCenter.currentNotificationCenter;
    [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert|UNAuthorizationOptionBadge
        completionHandler:^(BOOL granted,NSError *error){
            if (!granted || error) return;
            UNNotificationRequest *request=[UNNotificationRequest requestWithIdentifier:NSUUID.UUID.UUIDString
                content:content trigger:nil];
            [center addNotificationRequest:request withCompletionHandler:nil];
        }];
}

extern bool fp_pressure_still(const char *);

// Sent only with permission already granted: never ask while memory is short.
// The tab may close, or the pressure end, while permission is checked, so
// the main thread checks both again right before sending.
void fp_pressure_notify(const char *key,const char *name,double gib) {
    if (!ramSession) return;
    NSString *tab=@(key);
    UNMutableNotificationContent *content=tabNotice(text(@"Low Memory",@"메모리 부족"),pressureBody(@(name),gib),
        tab,ramSession);
    UNUserNotificationCenter *center=UNUserNotificationCenter.currentNotificationCenter;
    [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings){
        if (settings.authorizationStatus!=UNAuthorizationStatusAuthorized &&
            settings.authorizationStatus!=UNAuthorizationStatusProvisional) return;
        dispatch_async(dispatch_get_main_queue(),^{
            if (!fp_pressure_still(tab.UTF8String)) return;
            UNNotificationRequest *request=[UNNotificationRequest requestWithIdentifier:NSUUID.UUID.UUIDString
                content:content trigger:nil];
            [center addNotificationRequest:request withCompletionHandler:nil];
        });
    }];
}

static BOOL official(void) {
    return [NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.figma.Desktop"].count>0;
}

static BOOL valid(id value, NSUInteger limit) {
    return [value isKindOfClass:NSString.class] && [value length]<=limit &&
        [value UTF8String] && strlen([value UTF8String])==[value lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
}

static void status(NSString *key) {
    line.title=[text(@"Status: ",@"상태: ") stringByAppendingString:labels[key]];
}

@interface FPNotifications : NSObject <WKNavigationDelegate, WKScriptMessageHandler, UNUserNotificationCenterDelegate>
@property(nonatomic,strong) WKWebView *view;
@property(nonatomic,strong) WKContentWorld *world;
@property(nonatomic,strong) NSTimer *timer;
@property(nonatomic) NSUInteger generation;
@property(nonatomic) BOOL authorized, failed, loaded;
@property(nonatomic) NSTimeInterval retryAt;
@property(nonatomic) double backoff;
@end

@implementation FPNotifications
- (void)stop {
    WKWebView *view=self.view;
    self.view=nil;
    self.loaded=NO;
    view.navigationDelegate=nil;
    [view.configuration.userContentController removeScriptMessageHandlerForName:@"notify" contentWorld:self.world];
    [view stopLoading];
    [view evaluateJavaScript:@"globalThis.channel?.close()" inFrame:nil inContentWorld:self.world completionHandler:nil];
    NSApp.dockTile.badgeLabel=nil;
}

- (void)retry:(WKWebView *)view {
    if (view!=self.view) return;
    [self stop];
    status(@"retry");
    self.retryAt=NSProcessInfo.processInfo.systemUptime+self.backoff;
    self.backoff=MIN(600,self.backoff*2);
}

- (void)refresh {
    if (!self.authorized) return;
    if (official() || !fp_notify_regular()) {
        if (self.view) [self stop];
        status(official() ? @"paused" : @"regular");
        return;
    }
    if (self.failed) { status(@"auth"); return; }
    if (self.view) {
        if (self.loaded) {
            WKWebView *view=self.view;
            [view evaluateJavaScript:@"channel.tick()" inFrame:nil inContentWorld:self.world
                completionHandler:^(id value,NSError *error){ (void)value; if (error) [self retry:view]; }];
        }
        return;
    }
    if (NSProcessInfo.processInfo.systemUptime<self.retryAt) return;
    status(@"connecting");
    WKWebViewConfiguration *config=[WKWebViewConfiguration new];
    config.websiteDataStore=WKWebsiteDataStore.defaultDataStore;
    if (@available(macOS 14.0,*)) config.preferences.inactiveSchedulingPolicy=WKInactiveSchedulingPolicyNone;
    [config.userContentController addScriptMessageHandler:self contentWorld:self.world name:@"notify"];
    self.view=[[WKWebView alloc] initWithFrame:NSMakeRect(0,0,1,1) configuration:config];
    self.view.navigationDelegate=self;
    [self.view loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:page]]];
}

- (void)configure:(BOOL)enabled {
    NSUInteger generation=++self.generation;
    [self.timer invalidate];
    self.timer=nil;
    self.authorized=self.failed=NO;
    self.backoff=0.25;
    self.retryAt=0;
    toggle.state=enabled ? NSControlStateValueOn : NSControlStateValueOff;
    if (!enabled) { [self stop]; status(@"off"); return; }
    status(@"connecting");
    if (!NSBundle.mainBundle.bundleIdentifier) { status(@"denied"); return; }
    UNUserNotificationCenter *center=UNUserNotificationCenter.currentNotificationCenter;
    center.delegate=self;
    [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert|UNAuthorizationOptionBadge
        completionHandler:^(BOOL granted,NSError *error){
            dispatch_async(dispatch_get_main_queue(),^{
                if (generation!=self.generation) return;
                if (!granted || error) { status(@"denied"); return; }
                self.authorized=YES;
                [self refresh];
                self.timer=[NSTimer scheduledTimerWithTimeInterval:5 repeats:YES block:^(NSTimer *timer){
                    (void)timer;
                    [self refresh];
                }];
            });
        }];
}

- (void)change:(id)sender {
    BOOL enabled=toggle.state!=NSControlStateValueOn;
    fp_notify_save(enabled);
    [self configure:enabled];
}

- (void)webView:(WKWebView *)view decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))decision {
    BOOL ok=view==self.view && !self.loaded && action.targetFrame.mainFrame &&
        [action.request.URL.absoluteString isEqual:page];
    decision(ok ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
    if (!ok && !self.loaded) [self retry:view];
}

- (void)webView:(WKWebView *)view decidePolicyForNavigationResponse:(WKNavigationResponse *)response
    decisionHandler:(void (^)(WKNavigationResponsePolicy))decision {
    BOOL ok=[response.response.URL.absoluteString isEqual:page] &&
        [response.response.MIMEType isEqual:@"text/plain"] &&
        [(NSHTTPURLResponse *)response.response statusCode]==200;
    decision(ok ? WKNavigationResponsePolicyAllow : WKNavigationResponsePolicyCancel);
    if (!ok) [self retry:view];
}

- (void)webView:(WKWebView *)view didFinishNavigation:(WKNavigation *)navigation {
    if (view!=self.view || ![view.URL.absoluteString isEqual:page]) return;
    [view evaluateJavaScript:@(fp_notify_script()) inFrame:nil inContentWorld:self.world
        completionHandler:^(id value,NSError *error){
            (void)value;
            if (error) [self retry:view];
            else if (view==self.view) self.loaded=YES;
        }];
}
- (void)webView:(WKWebView *)view didFailProvisionalNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    [self retry:view];
}
- (void)webView:(WKWebView *)view didFailNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    [self retry:view];
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)view { [self retry:view]; }

- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    WKSecurityOrigin *origin=message.frameInfo.securityOrigin;
    if (!self.view || message.webView!=self.view || !message.frameInfo.mainFrame ||
        ![origin.protocol isEqual:@"https"] || ![origin.host isEqual:@"www.figma.com"] ||
        ![self.view.URL.absoluteString isEqual:page] || !fp_notify_regular() ||
        ![message.body isKindOfClass:NSDictionary.class]) return;
    NSDictionary *event=message.body;
    if (event.count!=1) return;
    NSString *state=event[@"status"];
    if (valid(state,16) && [@[@"connecting",@"connected",@"login",@"retry",@"subscription",@"auth"] containsObject:state]) {
        status(state);
        if ([state isEqual:@"connected"]) self.backoff=0.25;
        if ([state isEqual:@"auth"]) { self.failed=YES; [self stop]; }
        return;
    }
    NSNumber *bell=event[@"bell"];
    if ([bell isKindOfClass:NSNumber.class] && CFGetTypeID((__bridge CFTypeRef)bell)==CFBooleanGetTypeID()) {
        NSApp.dockTile.badgeLabel=bell.boolValue && !official() ? @"•" : nil;
        return;
    }
    NSDictionary *p=event[@"push"];
    if (![p isKindOfClass:NSDictionary.class] || p.count!=6 || !valid(p[@"id"],256) ||
        ![p[@"id"] length] || !valid(p[@"file"],128) || !valid(p[@"url"],8192) ||
        !valid(p[@"title"],2048) || !valid(p[@"subtitle"],2048) || !valid(p[@"body"],16384)) return;
    NSString *url=p[@"url"];
    if (url.length && !fp_notify_link(url.UTF8String,false)) return;
    NSWindow *key=NSApp.keyWindow;
    if (!fp_notify_display([p[@"id"] UTF8String],[p[@"file"] UTF8String],url.UTF8String,
                           NSApp.active,(uintptr_t)(__bridge void *)key,key.visible,key.miniaturized,official())) return;
    UNMutableNotificationContent *content=[UNMutableNotificationContent new];
    content.title=p[@"title"];
    content.subtitle=p[@"subtitle"];
    content.body=p[@"body"];
    content.userInfo=@{@"openUrl":url};
    UNNotificationRequest *request=[UNNotificationRequest requestWithIdentifier:NSUUID.UUID.UUIDString
        content:content trigger:nil];
    [UNUserNotificationCenter.currentNotificationCenter addNotificationRequest:request withCompletionHandler:nil];
}

- (void)userNotificationCenter:(UNUserNotificationCenter *)center willPresentNotification:(UNNotification *)notification
    withCompletionHandler:(void (^)(UNNotificationPresentationOptions))done {
    done(!ramWarning(notification.request.content.userInfo) && official() ? 0 : UNNotificationPresentationOptionBanner|UNNotificationPresentationOptionList);
}

- (void)userNotificationCenter:(UNUserNotificationCenter *)center didReceiveNotificationResponse:(UNNotificationResponse *)response
    withCompletionHandler:(void (^)(void))done {
    dispatch_async(dispatch_get_main_queue(),^{
        NSDictionary *info=response.notification.request.content.userInfo;
        FPResponse action=responseFor(info,response.actionIdentifier,ramSession);
        if (action==OpenTab || action==SleepTab) {
            // The sync confirmation can keep the main thread in a modal loop.
            done();
            if (valid(info[@"tab"],128)) fp_ram_open([info[@"tab"] UTF8String],action==SleepTab);
            return;
        } else if (action==OpenLink) {
            [NSApp activateIgnoringOtherApps:YES];
            NSString *url=response.notification.request.content.userInfo[@"openUrl"];
            if (valid(url,8192) && url.length) fp_notify_link(url.UTF8String,true);
        }
        done();
    });
}
@end

static FPNotifications *client;
void fp_install_notifications(NSMenu *menu, BOOL isolated) {
    labels=@{@"off":text(@"Off",@"꺼짐"), @"connecting":text(@"Connecting",@"연결 중"),
        @"connected":text(@"Connected",@"연결됨"), @"login":text(@"Login required",@"로그인 필요"),
        @"auth":text(@"Authentication failed",@"인증 실패"), @"denied":text(@"Notifications not allowed",@"알림 권한 없음"),
        @"retry":text(@"Disconnected — reconnecting",@"끊김 — 다시 연결 중"),
        @"subscription":text(@"Subscription failed — Figma may have changed",@"구독 실패 — Figma가 바뀌었을 수 있음"),
        @"regular":text(@"Waiting for a regular window",@"일반 창 대기 중"),
        @"paused":text(@"Paused while the official app is running",@"공식 앱 실행 중이라 쉬는 중")};
    client=[FPNotifications new];
    client.world=[WKContentWorld worldWithName:@"figma-plus.notifications"];
    toggle=[menu insertItemWithTitle:text(@"Receive Figma Notifications (Experimental)",@"Figma 알림 받기(실험)")
        action:isolated ? NULL : @selector(change:) keyEquivalent:@"" atIndex:3];
    toggle.target=client;
    line=[menu insertItemWithTitle:@"" action:NULL keyEquivalent:@"" atIndex:4];
    line.enabled=NO;
    [menu insertItem:NSMenuItem.separatorItem atIndex:5];
    UNNotificationAction *sleep=[UNNotificationAction actionWithIdentifier:ramSleep
        title:text(@"Sleep",@"잠재우기") options:UNNotificationActionOptionForeground];
    categories=[NSSet setWithObject:[UNNotificationCategory categoryWithIdentifier:ramCategory
        actions:@[sleep] intentIdentifiers:@[] options:UNNotificationCategoryOptionNone]];
    if (!isolated && NSBundle.mainBundle.bundleIdentifier) {
        ramSession=NSUUID.UUID.UUIDString;
        UNUserNotificationCenter *center=UNUserNotificationCenter.currentNotificationCenter;
        center.delegate=client;
        [center setNotificationCategories:categories];
    }
    if (!isolated && fp_notify_enabled()) [client configure:YES];
    else status(@"off");
}

BOOL fp_notifications_smoke(NSMenu *menu) {
    UNNotificationCategory *ram=categories.anyObject;
    UNNotificationAction *sleep=ram.actions.firstObject;
    return [ram.identifier isEqual:ramCategory] && ram.actions.count==1 &&
        [sleep.identifier isEqual:ramSleep] && [sleep.title isEqual:text(@"Sleep",@"잠재우기")] &&
        (sleep.options & UNNotificationActionOptionForeground) != 0 &&
        menu.numberOfItems>=6 && [menu itemAtIndex:3]==toggle && [menu itemAtIndex:4]==line &&
        [menu itemAtIndex:5].separatorItem && !line.enabled && toggle.state==NSControlStateValueOff &&
        [line.title isEqual:text(@"Status: Off",@"상태: 꺼짐")] && !client.view;
}
