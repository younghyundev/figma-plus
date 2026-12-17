#import <WebKit/WebKit.h>
#import <objc/runtime.h>
#import "alerts.h"

// WKUIDelegatePrivate.h (macOS 10.13+). WebKit caches respondsToSelector:
// when the UI delegate is set, before wry hands the webview to us.
@protocol FPBeforeUnload
- (void)_webView:(WKWebView *)web runBeforeUnloadConfirmPanelWithMessage:(NSString *)message
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(BOOL))reply;
@end

extern NSAlert *fp_warning(int kind);
typedef NS_ENUM(int, FPResult) { Unknown, Clean, Unsaved, TimedOut, Retired, LateBlank, Released };
typedef void (^FPCompletion)(FPResult);
static char lateKey, guardKey, smokeKey, simulateKey;
static void simulateConfirmation(WKWebView *web);

@interface FPNodeGuard : NSObject
@property(nonatomic) BOOL open, reload, expired, probing;
@property(nonatomic) NSUInteger generation;
@property(nonatomic, strong) id monitor;
@property(nonatomic, strong) WKNavigation *navigation;
@property(nonatomic, copy) FPCompletion done;
@property(nonatomic, copy) dispatch_block_t cleanup;
@property(nonatomic, copy) void (^reply)(BOOL);
@property(nonatomic, strong) NSAlert *alert;
@property(nonatomic, strong) id observer;
- (void)answer:(BOOL)allow;
@end
@implementation FPNodeGuard
- (void)answer:(BOOL)allow {
    void (^reply)(BOOL) = self.reply;
    self.reply = nil;
    self.generation++;
    if (self.monitor) [NSEvent removeMonitor:self.monitor];
    self.monitor = nil;
    if (self.observer) [NSNotificationCenter.defaultCenter removeObserver:self.observer];
    self.observer = nil;
    NSWindow *sheet = self.alert.window;
    self.alert = nil;
    [sheet.sheetParent endSheet:sheet returnCode:NSModalResponseCancel];
    if (reply) reply(allow);
}
- (void)dealloc {
    [self answer:NO];
    if (_done) _done(Unknown);
}
@end

static FPNodeGuard *guardFor(id web) {
    return objc_getAssociatedObject(web, &guardKey);
}

static FPNodeGuard *beginRequest(id web) {
    FPNodeGuard *guard = [FPNodeGuard new];
    objc_setAssociatedObject(web, &guardKey, guard, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    guard.open = YES;
    return guard;
}

static void finish(FPNodeGuard *guard, FPResult result) {
    if (!guard.open) return;
    guard.open = NO;
    guard.cleanup = nil;
    FPCompletion done = guard.done;
    guard.done = nil;
    guard.navigation = nil;
    [guard answer:NO];
    if (done) done(result);
}

// Only the navigation retains a late result handler. It cannot block a new
// request or complete that request's queue, even on the same view.
static void releaseRecord(WKNavigation *nav, FPResult result) {
    FPCompletion done = objc_getAssociatedObject(nav, &lateKey);
    if (!done) return;
    objc_setAssociatedObject(nav, &lateKey, nil, OBJC_ASSOCIATION_COPY_NONATOMIC);
    done(result);
}

static void retire(FPNodeGuard *guard) {
    WKNavigation *nav = guard.navigation;
    if (guard.probing && nav && guard.done) {
        objc_setAssociatedObject(nav, &lateKey, guard.done, OBJC_ASSOCIATION_COPY_NONATOMIC);
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC),
                       dispatch_get_main_queue(), ^{ releaseRecord(nav, Released); });
        finish(guard, Retired);
    } else {
        finish(guard, Unsaved);
    }
}

// Only stopLoading before a prompt needs a grace period. WebKit may omit
// both terminal callbacks, so bound it to one normal navigation budget.
static void armCleanup(FPNodeGuard *guard) {
    NSUInteger generation = ++guard.generation;
    __weak FPNodeGuard *weakGuard = guard;
    guard.cleanup = ^{
        FPNodeGuard *active = weakGuard;
        if (active.generation == generation) retire(active);
    };
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC),
                   dispatch_get_main_queue(), guard.cleanup);
}

static void expire(FPNodeGuard *guard, WKWebView *web);

static dispatch_block_t deadline(FPNodeGuard *guard, WKWebView *web) {
    NSUInteger generation = ++guard.generation;
    __weak FPNodeGuard *weakGuard = guard;
    __weak WKWebView *weakWeb = web;
    return ^{
        FPNodeGuard *active = weakGuard;
        if (active.generation == generation) expire(active, weakWeb);
    };
}

static void answerReload(FPNodeGuard *guard, WKWebView *web, BOOL allow) {
    if (!guard.reply) return;
    if (!allow) return retire(guard);
    [guard answer:YES];
    if (guard.open && !guard.reply)
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC),
                       dispatch_get_main_queue(), deadline(guard, web));
}

void fp_guard_closed(void *raw) {
    finish(guardFor((__bridge id)raw), Unknown);
}

static void confirm(__unused id delegate, __unused SEL selector, WKWebView *web, __unused NSString *message,
                    WKFrameInfo *frame, void (^reply)(BOOL)) {
    FPNodeGuard *guard = guardFor(web);
    if (!frame.isMainFrame || !guard.open) return reply(YES);
    // A second prompt must not start cleanup while the first sheet awaits input.
    if (guard.reply) return reply(NO);
    if (!guard.reload || guard.expired) {
        retire(guard);
        NSLog(@"Cancelled protected navigation after a beforeunload request");
        return reply(NO);
    }
    guard.generation++;
    guard.reply = reply;
    __weak FPNodeGuard *weakGuard = guard;
    __weak WKWebView *weakWeb = web;
    guard.observer = [NSNotificationCenter.defaultCenter addObserverForName:NSWindowWillCloseNotification
        object:web.window queue:nil usingBlock:^(__unused NSNotification *note) {
            finish(weakGuard, Unknown);
        }];
    dispatch_async(dispatch_get_main_queue(), ^{
        FPNodeGuard *current = weakGuard;
        if (!current.reply) return;
        NSWindow *host = weakWeb.window;
        if (!host) return finish(current, Unknown);
        current.alert = fp_warning(2);
        current.monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
            handler:^NSEvent *(NSEvent *event) {
                FPAlert *alert = (FPAlert *)weakGuard.alert;
                if (!alert || event.window != alert.window) return event;
                NSButton *button = [alert dismissButtonForEvent:event];
                if (!button) return event;
                [button performClick:nil];
                return nil;
            }];
        [current.alert beginSheetModalForWindow:host completionHandler:^(NSModalResponse response) {
            answerReload(weakGuard, weakWeb, response == NSAlertFirstButtonReturn);
        }];
    });
}

static void ended(WKWebView *web, WKNavigation *nav, BOOL committed) {
    FPNodeGuard *guard = guardFor(web);
    if (!nav) return;
    if (guard.navigation != nav) {
        if (objc_getAssociatedObject(nav, &lateKey)) {
            BOOL blank = committed && [web.URL.absoluteString isEqual:@"about:blank"];
            releaseRecord(nav, blank ? LateBlank : Released);
        }
        return;
    }
    BOOL blank = committed && guard.probing && [web.URL.absoluteString isEqual:@"about:blank"];
    finish(guard, blank ? Clean : Unknown);
}

typedef void (*CommitMethod)(id, SEL, WKWebView *, WKNavigation *);
typedef void (*FailureMethod)(id, SEL, WKWebView *, WKNavigation *, NSError *);

// Install once per delegate class and selector. Override inherited methods
// locally so other delegate classes keep their original behavior.
static BOOL observeNavigation(Class cls, SEL selector) {
    NSValue *installed = objc_getAssociatedObject(cls, selector);
    if (installed) return class_getMethodImplementation(cls, selector) == installed.pointerValue;
    Method method = class_getInstanceMethod(cls, selector);
    BOOL commit = selector == @selector(webView:didCommitNavigation:);
    IMP observer;
    if (commit) {
        CommitMethod original = method ? (CommitMethod)method_getImplementation(method) : NULL;
        observer = imp_implementationWithBlock(^(id delegate, WKWebView *web, WKNavigation *nav) {
            if (original) original(delegate, selector, web, nav);
            ended(web, nav, YES);
        });
    } else {
        FailureMethod original = method ? (FailureMethod)method_getImplementation(method) : NULL;
        observer = imp_implementationWithBlock(^(id delegate, WKWebView *web, WKNavigation *nav, NSError *error) {
            if (original) original(delegate, selector, web, nav, error);
            ended(web, nav, NO);
        });
    }
    if (!observer) return NO;
    class_replaceMethod(cls, selector, observer, method ? method_getTypeEncoding(method) : commit ? "v@:@@" : "v@:@@@");
    objc_setAssociatedObject(cls, selector, [NSValue valueWithPointer:observer], OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return class_getMethodImplementation(cls, selector) == observer;
}

static BOOL install(WKWebView *web) {
    id<WKUIDelegate> delegate = web.UIDelegate;
    id<WKNavigationDelegate> navigation = web.navigationDelegate;
    if (!delegate || !navigation) return NO;
    SEL selector = @selector(_webView:runBeforeUnloadConfirmPanelWithMessage:initiatedByFrame:completionHandler:);
    Class cls = object_getClass(delegate);
    if (![delegate respondsToSelector:selector])
        class_addMethod(cls, selector, (IMP)confirm, "v@:@@@@?");
    if (class_getMethodImplementation(cls, selector) != (IMP)confirm) return NO;
    Class navClass = object_getClass(navigation);
    if (!observeNavigation(navClass, @selector(webView:didCommitNavigation:)) ||
        !observeNavigation(navClass, @selector(webView:didFailProvisionalNavigation:withError:)) ||
        !observeNavigation(navClass, @selector(webView:didFailNavigation:withError:))) return NO;
    // Refresh WebKit's cached optional delegate methods for this view.
    web.UIDelegate = nil;
    web.UIDelegate = delegate;
    web.navigationDelegate = nil;
    web.navigationDelegate = navigation;
    return YES;
}

static void expire(FPNodeGuard *guard, WKWebView *web) {
    if (!guard.open || guard.reply || guard.expired) return;
    // Only a probe may cancel navigation. Let slow reloads and node links continue.
    if (!guard.probing || !guard.navigation) return finish(guard, Unknown);
    // A prompt can still arrive after an asynchronous stop.
    guard.expired = YES;
    armCleanup(guard);
    if (guard.done) guard.done(TimedOut);
    [web stopLoading];
}

void fp_simulate_unsaved(void *raw) {
    objc_setAssociatedObject((__bridge id)raw, &simulateKey, @YES, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
}

typedef void (*ProbeReply)(void *, int);
void fp_request(void *raw, const char *target, void *context, ProbeReply reply) {
    WKWebView *web = (__bridge WKWebView *)raw;
    FPCompletion done = ^(FPResult result) {
        dispatch_async(dispatch_get_main_queue(), ^{ reply(context, result); });
    };
    if (guardFor(web).open || !install(web)) return done(Unknown);
    FPNodeGuard *guard = beginRequest(web);
    guard.done = done;
    guard.probing = !target;
    guard.reload = target && !*target;
    __weak WKWebView *weakWeb = web;
    __weak FPNodeGuard *weakGuard = guard;
    // Include renderer response time in the probe budget. Never time out a user's sheet.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (target ? 15 : 3) * NSEC_PER_SEC),
                   dispatch_get_main_queue(), deadline(guard, web));
    if (target) {
        NSURL *url = [NSURL URLWithString:[NSString stringWithUTF8String:target]];
        guard.navigation = guard.reload ? [web reloadFromOrigin] :
            (url ? [web loadRequest:[NSURLRequest requestWithURL:url]] : nil);
        if (!guard.navigation) finish(guard, Unknown);
        return;
    }
    if (objc_getAssociatedObject(web, &simulateKey)) {
        guard.navigation = (id)[NSObject new];
        simulateConfirmation(web);
        NSCAssert(!guard.open, @"Confirmation must release the guard");
        return;
    }
    NSURL *original = web.URL;
    [web evaluateJavaScript:@"location.href" completionHandler:^(id href, NSError *error) {
        WKWebView *current = weakWeb;
        FPNodeGuard *active = weakGuard;
        if (!active.open) return;
        if (error || ![original isEqual:current.URL] || ![href isKindOfClass:NSString.class])
            return finish(active, Unknown);
        NSURL *blank = [NSURL URLWithString:@"about:blank"];
        active.navigation = [current loadRequest:[NSURLRequest requestWithURL:blank]];
        if (!active.navigation) finish(active, Unknown);
    }];
}

int fp_node_special(void *raw, const char *url, const char *script) {
    WKWebView *web = (__bridge WKWebView *)raw;
    NSMutableArray *requests = objc_getAssociatedObject(web, &smokeKey);
    if (requests) {
        beginRequest(web);
        [requests addObject:[NSString stringWithUTF8String:url]];
        return 1;
    }
    if (![NSUserDefaults.standardUserDefaults boolForKey:@"FPNodeLinkInPlace"]) return 0;
    [web evaluateJavaScript:[NSString stringWithUTF8String:script] completionHandler:nil];
    return 1;
}

@interface FPNodeMainFrame : NSObject
@end
@implementation FPNodeMainFrame
- (BOOL)isMainFrame { return YES; }
@end

static void simulateConfirmation(WKWebView *web) {
    id<FPBeforeUnload> delegate = (id)web.UIDelegate;
    [delegate _webView:web runBeforeUnloadConfirmPanelWithMessage:@"" initiatedByFrame:(id)[FPNodeMainFrame new]
        completionHandler:^(BOOL leave) { NSCAssert(!leave, @"Expected cancelled navigation"); }];
}

// Capture only the signed-out fixture's requests so it keeps its synthetic URL.
int fp_node_smoke(void *raw, const char *expected) {
    WKWebView *web = (__bridge WKWebView *)raw;
    if (!expected) {
        objc_setAssociatedObject(web, &smokeKey, [NSMutableArray new], OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        return install(web);
    }
    NSMutableArray *requests = objc_getAssociatedObject(web, &smokeKey);
    BOOL pending = *expected != 0;
    if (pending && (requests.count != 1 || ![requests.firstObject isEqual:[NSString stringWithUTF8String:expected]]))
        return 0;
    if (!pending && requests.count) return 0;
    [requests removeAllObjects];
    __block int calls = 0;
    __block BOOL leave = NO;
    id<FPBeforeUnload> delegate = (id)web.UIDelegate;
    [delegate _webView:web runBeforeUnloadConfirmPanelWithMessage:@"" initiatedByFrame:(id)[FPNodeMainFrame new]
        completionHandler:^(BOOL answer) { calls++; leave = answer; }];
    if (!pending) objc_setAssociatedObject(web, &smokeKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return calls == 1 && leave != pending && !guardFor(web).open;
}

@interface FPNodeTestDelegate : NSObject <WKNavigationDelegate>
@property(nonatomic) NSUInteger calls, stops;
@end
@implementation FPNodeTestDelegate
- (NSURL *)URL { return [NSURL URLWithString:@"about:blank"]; }
- (void)stopLoading { self.stops++; }
- (void)webView:(WKWebView *)web didCommitNavigation:(__unused WKNavigation *)nav {
    if (guardFor(web).open) self.calls++;
}
@end

int fp_node_check_lifetime(void) {
    @autoreleasepool {
        FPNodeTestDelegate *delegate = [FPNodeTestDelegate new];
        WKWebView *web = (id)delegate;
        WKNavigation *nav = (id)[NSObject new];
        if (!observeNavigation(delegate.class, @selector(webView:didCommitNavigation:)) ||
            !observeNavigation(delegate.class, @selector(webView:didFailNavigation:withError:)) ||
            !observeNavigation(delegate.class, @selector(webView:didFailProvisionalNavigation:withError:))) return 0;
        FPNodeGuard *guard = beginRequest(web);
        guard.navigation = nav;
        guard.probing = YES;
        __block int calls = 0;
        __block FPResult last = Unknown;
        guard.done = ^(FPResult result) { calls++; last = result; };
        [delegate webView:web didCommitNavigation:(id)[NSObject new]];
        if (!guard.open || calls) return 0;
        expire(guard, web);
        __block BOOL leave = YES;
        confirm(nil, NULL, web, @"", (id)[FPNodeMainFrame new], ^(BOOL value){ leave = value; });
        if (leave || guard.open || calls != 2 || last != Retired) return 0;
        [delegate webView:web didCommitNavigation:nav];
        if (delegate.calls != 1 || guard.open || calls != 3 || last != LateBlank) return 0;
        NSError *error = [NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorCancelled userInfo:nil];
        guard = beginRequest(web);
        guard.navigation = nav;
        [delegate webView:web didFailProvisionalNavigation:nav withError:error];
        if (guard.open) return 0;
        guard = beginRequest(web);
        guard.navigation = nav;
        __block int answers = 0;
        guard.reply = ^(BOOL allow){ answers++; leave = allow; };
        guard.reload = YES;
        confirm(nil, NULL, web, @"", (id)[FPNodeMainFrame new], ^(BOOL value){ leave = value; });
        if (leave || guard.cleanup || answers) return 0;
        fp_guard_closed((__bridge void *)web);
        [delegate webView:web didFailNavigation:nav withError:error];
        [guard answer:YES];
        return !leave && answers == 1 && !guard.open;
    }
}

int fp_node_check_cancel(int scenario) {
    @autoreleasepool {
        FPNodeTestDelegate *delegate = [FPNodeTestDelegate new];
        WKWebView *web = (id)delegate;
        FPNodeGuard *guard = beginRequest(web);
        WKNavigation *nav = (id)[NSObject new];
        guard.navigation = nav;
        guard.probing = YES;
        __block int calls = 0;
        __block FPResult first = Unknown, last = Unknown;
        guard.done = ^(FPResult result) {
            if (!calls++) first = result;
            last = result;
        };
        if (scenario == 5 || scenario == 7 || scenario == 8) {
            guard.reload = scenario != 8;
            guard.probing = NO;
            if (scenario == 5) {
                dispatch_block_t initial = deadline(guard, web);
                guard.reply = ^(BOOL allow){ last = allow ? Clean : Unknown; };
                expire(guard, web);
                if (!guard.reply || !guard.open || calls || delegate.stops) return -5;
                answerReload(guard, web, YES);
                initial();
                if (last != Clean || !guard.open || guard.expired || delegate.stops) return -6;
            }
            expire(guard, web);
            return !delegate.stops && !guard.open && !guard.cleanup && calls == 1 && last == Unknown;
        }
        if (scenario == 0 || scenario == 6) {
            expire(guard, web);
            if (delegate.stops != 1 || !guard.cleanup || first != TimedOut) return -4;
            guard.cleanup();
        } else {
            __block BOOL leave = YES;
            confirm(nil, NULL, web, @"", (id)[FPNodeMainFrame new], ^(BOOL value){ leave = value; });
            if (leave) return -1;
            if (first != Retired) return -2;
        }
        if (guard.open || last != Retired) return -3;
        FPNodeGuard *next = beginRequest(web);
        if (scenario == 3) {
            fp_guard_closed((__bridge void *)web);
            return !next.open;
        }
        BOOL commit = scenario == 4 || scenario == 6;
        ended(web, nav, commit);
        ended(web, nav, NO);
        return next.open && calls == (scenario == 0 || scenario == 6 ? 3 : 2)
            && last == (commit ? LateBlank : Released);
    }
}
