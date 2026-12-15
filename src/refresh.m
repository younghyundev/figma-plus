#import <WebKit/WebKit.h>

// WebKit SPI, scoped to the WKPreferences of each selected webview.
// Never write WebKit or Safari defaults. Fall back to stock WebKit if absent.
@interface WKPreferences (FPFrameRate)
+ (NSArray *)_features;
- (void)_setEnabled:(BOOL)enabled forFeature:(id)feature;
- (BOOL)_isEnabledForFeature:(id)feature;
@end

static NSString *const disabledKey=@"FPDisableHighRefresh";
static id frameFeature;
static NSHashTable<WKWebView *> *selectedViews;
static NSMenuItem *refreshItem;
static BOOL highRefresh;

static void configure(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        if (![WKPreferences respondsToSelector:@selector(_features)] ||
            ![WKPreferences instancesRespondToSelector:@selector(_setEnabled:forFeature:)] ||
            ![WKPreferences instancesRespondToSelector:@selector(_isEnabledForFeature:)]) return;
        @try {
            for (id feature in [WKPreferences _features]) {
                if ([feature respondsToSelector:@selector(key)] &&
                    [[feature valueForKey:@"key"] isEqual:@"PreferPageRenderingUpdatesNear60FPSEnabled"]) {
                    frameFeature=feature;
                    break;
                }
            }
        } @catch (NSException *exception) { frameFeature=nil; }
        selectedViews=[NSHashTable weakObjectsHashTable];
        highRefresh=frameFeature && ![NSUserDefaults.standardUserDefaults boolForKey:disabledKey];
    });
}

// The WebContent process receives preference updates asynchronously. A
// visibility change in the same turn may still use the previous cadence.
static void refreshPacing(WKWebView *web, BOOL high) {
    __weak WKWebView *weakWeb=web;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 120*NSEC_PER_MSEC),dispatch_get_main_queue(),^{
        WKWebView *view=weakWeb;
        if (!view || view.hidden || !view.window || highRefresh!=high ||
            ![selectedViews containsObject:view]) return;
        BOOL focused=view.window.firstResponder==view;
        view.hidden=YES;
        // Separate the two events so WebKit does not coalesce them. A tab
        // switched away or closed during the transition must stay hidden.
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 50*NSEC_PER_MSEC),dispatch_get_main_queue(),^{
            WKWebView *current=weakWeb;
            if (!current || !current.hidden || ![selectedViews containsObject:current]) return;
            current.hidden=NO;
            if (focused && current.window.isKeyWindow) [current.window makeFirstResponder:current];
        });
    });
}

static BOOL applyRate(WKWebView *web, BOOL high) {
    if (!frameFeature) return NO;
    @try {
        WKPreferences *prefs=web.configuration.preferences;
        if ([prefs _isEnabledForFeature:frameFeature] != !high)
            [prefs _setEnabled:!high forFeature:frameFeature];
        return [prefs _isEnabledForFeature:frameFeature] == !high;
    } @catch (NSException *exception) { return NO; }
}

static void disableUnsupported(void) {
    for (WKWebView *web in selectedViews) applyRate(web,NO);
    frameFeature=nil;
    highRefresh=NO;
    refreshItem.state=NSControlStateValueOff;
    refreshItem.enabled=NO;
}

void fp_refresh_selected(void *raw, int selected) {
    configure();
    if (!frameFeature) return;
    WKWebView *web=(__bridge WKWebView *)raw;
    if (selected) [selectedViews addObject:web];
    else [selectedViews removeObject:web];
    if (!applyRate(web,selected && highRefresh)) disableUnsupported();
}

@interface FPRefreshMenu : NSObject
@end
@implementation FPRefreshMenu
- (BOOL)validateMenuItem:(NSMenuItem *)item { return frameFeature!=nil && item==refreshItem; }
- (void)toggle:(id)sender {
    if (!frameFeature) return;
    highRefresh=!highRefresh;
    for (WKWebView *web in selectedViews.allObjects) {
        if (!applyRate(web,highRefresh)) { disableUnsupported(); return; }
        refreshPacing(web,highRefresh);
    }
    refreshItem.state=highRefresh ? NSControlStateValueOn : NSControlStateValueOff;
    if (sender) [NSUserDefaults.standardUserDefaults setBool:!highRefresh forKey:disabledKey];
}
@end

void fp_refresh_menu(void) {
    configure();
    static FPRefreshMenu *target;
    NSMenu *menu=NSApp.mainMenu.itemArray.firstObject.submenu;
    if (!menu || refreshItem.menu==menu) return;
    target=[FPRefreshMenu new];
    BOOL ko=[NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"];
    refreshItem=[[NSMenuItem alloc] initWithTitle:ko ? @"고주사율 모드" : @"High Refresh Rate"
        action:@selector(toggle:) keyEquivalent:@""];
    refreshItem.target=target;
    refreshItem.enabled=frameFeature!=nil;
    refreshItem.state=highRefresh ? NSControlStateValueOn : NSControlStateValueOff;
    [menu insertItem:refreshItem atIndex:MIN(2,menu.numberOfItems)];
    [menu insertItem:NSMenuItem.separatorItem atIndex:MIN(3,menu.numberOfItems)];
}

// Smoke tests never change the user's preference.
int fp_refresh_check(void *raw, int selected, int toggle) {
    if (!frameFeature) return -1;
    WKWebView *web=(__bridge WKWebView *)raw;
    if (toggle>0) [(FPRefreshMenu *)refreshItem.target toggle:nil];
    BOOL expected=selected && highRefresh;
    if (!refreshItem.menu || [selectedViews containsObject:web]!=(BOOL)selected ||
        [web.configuration.preferences _isEnabledForFeature:frameFeature]!=!expected) return 0;
    if (!selected) return 1;
    if (@available(macOS 12.0,*)) {
        web.window.level=NSFloatingWindowLevel;
        NSScreen *screen=web.window.screen;
        for (NSScreen *candidate in NSScreen.screens) {
            if (candidate.maximumFramesPerSecond>screen.maximumFramesPerSecond) {
                screen=candidate;
                NSRect frame=screen.visibleFrame;
                [web.window setFrameOrigin:NSMakePoint(NSMinX(frame), NSMinY(frame))];
            }
        }
        NSString *script=@"return await new Promise(resolve=>{let start, n=0; function tick(t){"
            "if(!start)start=t;else ++n;if(t-start>=1200)resolve(Math.round(1000*n/(t-start)));"
            "else requestAnimationFrame(tick)}requestAnimationFrame(tick)})";
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 500*NSEC_PER_MSEC),dispatch_get_main_queue(),^{
            if (web.hidden || !web.window || ![selectedViews containsObject:web]) return;
            [web callAsyncJavaScript:script arguments:@{} inFrame:nil inContentWorld:WKContentWorld.defaultClientWorld
            completionHandler:^(id value, NSError *error) {
                NSLog(@"Refresh sample high=%d screen=%ldHz rAF=%@",expected,
                    (long)web.window.screen.maximumFramesPerSecond,error ? @"unavailable":value);
            }];
        });
    }
    return expected ? 2 : 1;
}
