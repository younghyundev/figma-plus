#import <WebKit/WebKit.h>
#import "alerts.h"

extern int fp_scale(int value, int delta);
extern int fp_plan_reload(void);
extern int fp_next_reload(void);
extern void fp_install_updates(const char *, BOOL);
extern void fp_install_whats_new(NSMenu *, const char *, BOOL);
extern int fp_smoke_whats_new(void);


static NSHashTable<WKWebView *> *views;
static NSString *const scaleKey=@"FPInterfaceScale";
static NSMenu *scaleMenu;
static NSInteger scale;
static BOOL isolated, reloading;
static NSMutableDictionary *testDefaults;
static NSInteger pending, peak, started;
static NSEventModifierFlags const modifiers=NSEventModifierFlagShift|NSEventModifierFlagCommand|NSEventModifierFlagOption;

static NSString *text(NSString *en, NSString *ko) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"] ? ko : en;
}

static int savedScale(void) {
    id value=isolated ? testDefaults[scaleKey] : [NSUserDefaults.standardUserDefaults objectForKey:scaleKey];
    if (![value isKindOfClass:NSNumber.class] || ![value isEqual:@([value intValue])]) return 100;
    return fp_scale([value intValue],0);
}

void fp_configure_controls(int testing) {
    isolated=testing;
    if (isolated) testDefaults=[NSMutableDictionary new];
    scale=savedScale();
    views=[NSHashTable weakObjectsHashTable];
}

void fp_attach_view(void *raw) {
    WKWebView *web=(__bridge WKWebView *)raw;
    [views addObject:web];
    web.pageZoom=scale/100.0;
}

// Main-thread with_webview can succeed without calling its closure.
static void fillSlots(int (^next)(void)) {
    while (pending<2 && next()) {}
    if (!pending) reloading=NO;
}

static void pump(void) {
    fillSlots(^{ return fp_next_reload(); });
}

static BOOL canReload(BOOL committed, NSURL *url) {
    return committed && url && ![url.absoluteString isEqual:@"about:blank"];
}

static BOOL releaseIfFinished(BOOL attached, BOOL loading, NSTimeInterval remaining) {
    if (attached && loading && remaining>0) return NO;
    pending--;
    return YES;
}

// The deadline limits queue waiting time, not the lifetime of a navigation.
static void pollReload(WKWebView *view, NSTimer *timer, NSTimeInterval remaining, int (^next)(void)) {
    if (!releaseIfFinished(view.window!=nil,view.loading,remaining)) return;
    [timer invalidate];
    fillSlots(next);
}

void fp_track_reload(void *raw, int crashed, const char *original) {
    WKWebView *web=(__bridge WKWebView *)raw;
    if (!web.window) return;
    // Recreating a crashed view already started its navigation.
    if (!crashed && (!canReload(web.backForwardList.currentItem!=nil,web.URL) || ![web reloadFromOrigin])) {
        NSURL *url=[NSURL URLWithString:[NSString stringWithUTF8String:original]];
        if (!url || ![web loadRequest:[NSURLRequest requestWithURL:url]]) return;
    }
    started++;
    pending++;
    peak=MAX(peak,pending);
    __weak WKWebView *weakWeb=web;
    NSTimeInterval deadline=NSProcessInfo.processInfo.systemUptime+60;
    [NSTimer scheduledTimerWithTimeInterval:0.1 repeats:YES block:^(NSTimer *timer){
        pollReload(weakWeb,timer,deadline-NSProcessInfo.processInfo.systemUptime,^{ return fp_next_reload(); });
    }];
}

@interface FPReloadProbe : NSObject
@property BOOL stopped;
@end
@implementation FPReloadProbe
- (id)window { return self; }
- (BOOL)isLoading { return !self.stopped; }
- (void)stopLoading { self.stopped=YES; }
@end

int fp_test_reload_slots(void) {
    __block int calls=0;
    reloading=YES;
    fillSlots(^{ return ++calls<=2 ? 1 : 0; });
    if (reloading || pending || calls!=3) return 0;
    reloading=YES;
    pending=2;
    if (releaseIfFinished(YES,YES,1) || !releaseIfFinished(NO,YES,1) || pending!=1) return 0;
    fillSlots(^{ pending++; calls++; return 1; });
    if (pending!=2 || calls!=4 || !reloading) return 0;
    @autoreleasepool {
        FPReloadProbe *probe=[FPReloadProbe new];
        NSTimer *timer=[NSTimer timerWithTimeInterval:0.1 repeats:YES block:^(NSTimer *t){ (void)t; }];
        if (!timer.valid) return 0;
        pollReload((id)probe,timer,0,^{ pending++; calls++; return 1; });
        if (timer.valid || probe.stopped || pending!=2 || calls!=5 || !reloading) return 0;
    }
    if (!releaseIfFinished(YES,NO,1) || !releaseIfFinished(YES,NO,1)) return 0;
    fillSlots(^{ return 0; });
    return !reloading && pending==0;
}

int fp_test_reload_target(void) {
    @autoreleasepool {
        NSURL *url=[NSURL URLWithString:@"https://www.figma.com/"];
        return canReload(YES,url) && !canReload(NO,url) && !canReload(YES,nil) &&
            !canReload(YES,[NSURL URLWithString:@"about:blank"]);
    }
}

static void beginReload(void) {
    if (reloading) return;
    reloading=YES;
    peak=started=0;
    NSMutableSet *stores=[NSMutableSet set];
    // A crashed regular tab may have no surviving view for its store.
    if (fp_plan_reload()) [stores addObject:WKWebsiteDataStore.defaultDataStore];
    for (WKWebView *web in views.allObjects) [stores addObject:web.configuration.websiteDataStore];
    NSSet *types=[NSSet setWithObjects:WKWebsiteDataTypeDiskCache,WKWebsiteDataTypeMemoryCache,nil];
    dispatch_group_t group=dispatch_group_create();
    for (WKWebsiteDataStore *store in stores) {
        dispatch_group_enter(group);
        [store removeDataOfTypes:types modifiedSince:NSDate.distantPast completionHandler:^{
            dispatch_group_leave(group);
        }];
    }
    dispatch_group_notify(group,dispatch_get_main_queue(),^{ pump(); });
}

// Setting Escape on the default button clears AppKit's Return binding.
@implementation FPAlert
// Key events only: reading characters from any other event raises.
- (NSButton *)dismissButtonForEvent:(NSEvent *)event {
    if (event.type!=NSEventTypeKeyDown || ![event.charactersIgnoringModifiers isEqual:@"\033"] ||
        (event.modifierFlags & (modifiers|NSEventModifierFlagControl))) return nil;
    return self.buttons[self.dismissIndex];
}
- (NSModalResponse)runModal {
    id monitor=[NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^NSEvent *(NSEvent *event){
        if (event.window!=self.window) return event;
        NSButton *button=[self dismissButtonForEvent:event];
        if (!button) return event;
        [button performClick:nil];
        return nil;
    }];
    NSModalResponse response=[super runModal];
    [NSEvent removeMonitor:monitor];
    return response;
}
- (NSButton *)smokeEscape {
    return [self dismissButtonForEvent:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:0 timestamp:0 windowNumber:0 context:nil
        characters:@"\033" charactersIgnoringModifiers:@"\033" isARepeat:NO keyCode:53]];
}
@end

static FPAlert *reloadAlert(void) {
    FPAlert *alert=[FPAlert new];
    alert.alertStyle=NSAlertStyleWarning;
    alert.messageText=text(@"Reload all tabs?",@"모든 탭을 다시 불러올까요?");
    alert.informativeText=text(@"You may lose unsynced changes. Wait for Figma to sync before reloading.",
        @"동기화되지 않은 변경 사항이 사라질 수 있습니다. Figma에서 동기화가 끝난 뒤 다시 불러오세요.");
    NSButton *reload=[alert addButtonWithTitle:text(@"Reload All Tabs",@"모든 탭 다시 불러오기")];
    NSButton *cancel=[alert addButtonWithTitle:text(@"Cancel",@"취소")];
    alert.dismissIndex=1;
    alert.window.defaultButtonCell=cancel.cell;
    reload.keyEquivalent=@"";
    return alert;
}

void fp_reload_all(void) {
    if (reloading) return;
    NSAlert *alert=reloadAlert();
    if (alert.runModal==NSAlertFirstButtonReturn) beginReload();
}

@interface FPControls : NSObject
@end
@implementation FPControls
+ (void)changeScale:(NSMenuItem *)item {
    scale=item.tag ? fp_scale((int)scale,(int)item.tag) : 100;
    if (isolated) testDefaults[scaleKey]=@(scale);
    else [NSUserDefaults.standardUserDefaults setInteger:scale forKey:scaleKey];
    [scaleMenu itemAtIndex:0].title=[NSString stringWithFormat:@"%ld%%",(long)scale];
    for (WKWebView *web in views.allObjects) web.pageZoom=scale/100.0;
}
+ (void)reloadAll:(id)sender { fp_reload_all(); }
@end

static NSMenu *submenu(NSMenu *parent, NSString *title) {
    NSMenuItem *item=[parent insertItemWithTitle:title action:nil keyEquivalent:@"" atIndex:0];
    item.submenu=[[NSMenu alloc] initWithTitle:title];
    return item.submenu;
}

static NSArray *labels(void) {
    return @[text(@"Reset to Default",@"기본 설정으로 재설정"),text(@"Make Larger",@"확대"),text(@"Make Smaller",@"축소")];
}

static NSString *const scaleKeys[]={@"0",@"=",@"-"};

static NSInteger scaleIndex(NSString *key) {
    if ([key isEqual:@"+"]) key=@"=";
    for (NSInteger i=0;i<3;i++)
        if ([scaleKeys[i] isEqual:key]) return i+1;
    return NSNotFound;
}

static NSInteger scaleShortcut(NSString *base, NSString *shifted) {
    // Shift produces "=" on German 0 and Japanese minus.
    NSInteger index=scaleIndex(base);
    return index==NSNotFound ? scaleIndex(shifted) : index;
}

int fp_test_scale_shortcuts(void) {
    // Each row pairs base and shifted characters for reset, larger and smaller.
    NSString *const layouts[][6]={
        {@"0",@")",@"=",@"+",@"-",@"_"}, // US and Korean
        {@"0",@"=",@"+",@"*",@"-",@"_"}, // German QWERTZ
        {@"0",@"0",@";",@"+",@"-",@"="}, // Japanese JIS
        {@"à",@"0",@"=",@"+",@"-",@"6"}, // French AZERTY
        {@"0",@"0",@"+",@"+",@"-",@"-"}, // Numeric keypad
    };
    for (size_t row=0;row<sizeof(layouts)/sizeof(layouts[0]);row++)
        for (NSInteger i=0;i<3;i++)
            if (scaleShortcut(layouts[row][2*i],layouts[row][2*i+1])!=i+1) return 0;
    return scaleShortcut(nil,@"=")==2 && scaleShortcut(@"x",@"X")==NSNotFound;
}

static NSEvent *scaleKeyDown(NSEvent *event) {
    if ((event.modifierFlags & (modifiers|NSEventModifierFlagControl))!=modifiers || NSApp.modalWindow)
        return event;
    NSInteger index=scaleShortcut([event charactersByApplyingModifiers:0],event.charactersIgnoringModifiers);
    if (index==NSNotFound) return event;
    [scaleMenu performActionForItemAtIndex:index];
    return nil;
}

void fp_install_controls(const char *version) {
    fp_install_updates(version,isolated);
    NSMenu *view=[NSApp.mainMenu itemWithTitle:@"View"].submenu;
    NSMenu *help=[NSApp.mainMenu itemWithTitle:@"Help"].submenu ?: NSApp.helpMenu;
    scaleMenu=submenu(view,text(@"Interface Scale",@"인터페이스 크기"));
    [view insertItem:NSMenuItem.separatorItem atIndex:1];
    scaleMenu.autoenablesItems=NO;
    NSMenuItem *percent=[scaleMenu addItemWithTitle:[NSString stringWithFormat:@"%ld%%",(long)scale]
        action:nil keyEquivalent:@""];
    percent.enabled=NO;
    NSArray *titles=labels();
    for (NSInteger i=0;i<3;i++) {
        NSMenuItem *item=[scaleMenu addItemWithTitle:titles[i] action:@selector(changeScale:)
            keyEquivalent:scaleKeys[i]];
        item.keyEquivalentModifierMask=modifiers;
        item.target=FPControls.class;
        item.tag=i==2 ? -1 : i;
    }
    NSMenu *trouble=submenu(help,text(@"Troubleshooting",@"문제 해결"));
    NSMenuItem *reload=[trouble addItemWithTitle:text(@"Reload All Tabs",@"모든 탭 다시 불러오기")
        action:@selector(reloadAll:) keyEquivalent:@""];
    reload.target=FPControls.class;
    // Appended after Troubleshooting, which keeps its place.
    fp_install_whats_new(help,version,isolated);
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^NSEvent *(NSEvent *event){
        return scaleKeyDown(event);
    }];
}

static int checkScale(int expected) {
    if (scale!=expected) return 1;
    if (savedScale()!=expected) return 2;
    if (![[scaleMenu itemAtIndex:0].title isEqual:[NSString stringWithFormat:@"%d%%",expected]]) return 3;
    for (WKWebView *view in views.allObjects)
        if (fabs(view.pageZoom-expected/100.0)>0.001) return 4;
    return 0;
}

int fp_smoke_controls(void *raw) {
    if (!isolated) return 1;
    WKWebView *web=(__bridge WKWebView *)raw;
    FPAlert *alert=reloadAlert();
    if ([alert smokeEscape]!=alert.buttons[1]) return 2;
    if (alert.buttons[0].keyEquivalent.length) return 3;
    if (alert.window.defaultButtonCell!=alert.buttons[1].cell) return 4;
    if (![alert.buttons[1].keyEquivalent isEqual:@"\r"]) return 5;
    int update=fp_smoke_updates();
    if (update) return update;
    int notes=fp_smoke_whats_new();
    if (notes) return notes;

    NSMenu *view=scaleMenu.supermenu;
    if (!view) return 30;
    if (view.numberOfItems<3) return 31;
    if (![view itemAtIndex:1].separatorItem) return 32;
    if ([view itemAtIndex:2].separatorItem) return 33;
    if ([view itemAtIndex:0].submenu!=scaleMenu) return 34;
    if (scaleMenu.numberOfItems!=4) return 35;
    if ([scaleMenu itemAtIndex:0].enabled) return 36;
    for (int i=0;i<3;i++) {
        NSMenuItem *item=[scaleMenu itemAtIndex:i+1];
        if (![item.title isEqual:labels()[i]]) return 40+i;
        if (item.keyEquivalentModifierMask!=modifiers) return 43+i;
        if (![item.keyEquivalent isEqual:@[@"0",@"=",@"-"][i]]) return 46+i;
    }
    if (!web.window) return 50;
    if (![views containsObject:web]) return 51;
    if (scaleIndex(@"x")!=NSNotFound) return 52;
    BOOL active=NSApp.active;
    if (active) {
        [web.window makeKeyAndOrderFront:nil];
        if (![web.window makeFirstResponder:web]) return 53;
        if (NSApp.keyWindow!=web.window) return 54;
    } else {
        fprintf(stderr,"Interface scale key routing not checked: app inactive\n");
    }

    // Keep physical key codes unrelated to the characters. Each pass ends at 100%.
    NSArray *keys=@[@"=",@"-",@"+",@"0",@"+",@"-",@"+",@"0"];
    NSMutableArray<NSEvent *> *events=[NSMutableArray new];
    for (int i=0;i<8;i++) {
        NSString *character=keys[i];
        NSEventModifierFlags flags=modifiers | (i>=4 ? NSEventModifierFlagNumericPad : 0);
        NSEvent *key=[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:flags
            timestamp:0 windowNumber:web.window.windowNumber context:nil characters:character charactersIgnoringModifiers:character
            isARepeat:NO keyCode:0];
        int expected=i%2 ? 100 : 110;
        int base=100+10*i;
        if (active) [NSApp sendEvent:key];
        else if (scaleKeyDown(key)) return base;
        int error=checkScale(expected);
        if (error) return base+error;
        if (!active) [events addObject:key];
    }
    // Replay the actual menu equivalents independently. Only the monitor aliases "+" to "=".
    if (!active) {
        int sequence[]={0,1,0,3};
        for (int i=0;i<4;i++) {
            int base=200+10*i;
            if (![scaleMenu performKeyEquivalent:events[sequence[i]]]) return base;
            int error=checkScale(i%2 ? 100 : 110);
            if (error) return base+error;
        }
    }
    beginReload();
    return 0;
}

int fp_smoke_reload(void) { return started>=2 && peak==2; }
