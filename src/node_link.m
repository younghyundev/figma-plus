#import <WebKit/WebKit.h>
#import <objc/runtime.h>

// WKUIDelegatePrivate.h (macOS 10.13+). WebKit caches respondsToSelector:
// when the UI delegate is set, before wry hands the webview to us.
@protocol FPBeforeUnload
- (void)_webView:(WKWebView *)web runBeforeUnloadConfirmPanelWithMessage:(NSString *)message
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(BOOL))reply;
@end

static char guardKey, smokeKey;

@interface FPNodeGuard : NSObject
@property(nonatomic) NSUInteger generation;
@property(nonatomic) BOOL open;
@end
@implementation FPNodeGuard
@end

static FPNodeGuard *guardFor(id web) {
    return objc_getAssociatedObject(web, &guardKey);
}

static NSUInteger beginRequest(id web) {
    FPNodeGuard *guard = guardFor(web);
    if (!guard) {
        guard = [FPNodeGuard new];
        objc_setAssociatedObject(web, &guardKey, guard, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    guard.open = YES;
    return ++guard.generation;
}

// wry reports Started at main-frame commit, even after a redirect.
void fp_node_started(void *raw) {
    guardFor((__bridge id)raw).open = NO;
}

static BOOL shouldLeave(id web, BOOL mainFrame) {
    FPNodeGuard *guard = guardFor(web);
    if (!mainFrame || !guard.open) return YES;
    // A late confirmation has no reliable destination. Protect unsaved edits
    // even if this briefly cancels a navigation initiated by the user.
    guard.open = NO;
    return NO;
}

static void confirm(__unused id delegate, __unused SEL selector, WKWebView *web, __unused NSString *message,
                    WKFrameInfo *frame, void (^reply)(BOOL)) {
    BOOL leave = shouldLeave(web, frame.isMainFrame);
    if (!leave) NSLog(@"Cancelled navigation during node link protection after a beforeunload request");
    reply(leave);
}

typedef void (*FailureMethod)(id, SEL, WKWebView *, WKNavigation *, NSError *);

// Install once per delegate class and selector. Override inherited methods
// locally so other delegate classes keep their original behavior.
static BOOL observeFailure(Class cls, SEL selector) {
    NSValue *installed = objc_getAssociatedObject(cls, selector);
    if (installed) return class_getMethodImplementation(cls, selector) == installed.pointerValue;
    Method method = class_getInstanceMethod(cls, selector);
    FailureMethod original = method ? (FailureMethod)method_getImplementation(method) : NULL;
    IMP observer = imp_implementationWithBlock(^(id delegate, WKWebView *web, WKNavigation *nav, NSError *error) {
        if (original) original(delegate, selector, web, nav, error);
        guardFor(web).open = NO;
    });
    if (!observer) return NO;
    class_replaceMethod(cls, selector, observer, method ? method_getTypeEncoding(method) : "v@:@@@");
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
    if (!observeFailure(navClass, @selector(webView:didFailProvisionalNavigation:withError:)) ||
        !observeFailure(navClass, @selector(webView:didFailNavigation:withError:))) return NO;
    // Refresh WebKit's cached optional delegate methods for this view.
    web.UIDelegate = nil;
    web.UIDelegate = delegate;
    web.navigationDelegate = nil;
    web.navigationDelegate = navigation;
    return YES;
}

int fp_node_in_place(void *raw) {
    if (objc_getAssociatedObject((__bridge WKWebView *)raw, &smokeKey)) return 0;
    return [NSUserDefaults.standardUserDefaults boolForKey:@"FPNodeLinkInPlace"];
}

static void evaluated(id web, NSUInteger generation, BOOL failed, void (^schedule)(dispatch_block_t)) {
    FPNodeGuard *guard = guardFor(web);
    if (!guard.open || guard.generation != generation) return;
    if (failed) {
        guard.open = NO;
        return;
    }
    schedule(^{
        if (guard.generation == generation) guard.open = NO;
    });
}

void fp_node_request(void *raw, const char *script, int inPlace) {
    WKWebView *web = (__bridge WKWebView *)raw;
    NSString *js = [NSString stringWithUTF8String:script];
    if (inPlace) {
        [web evaluateJavaScript:js completionHandler:nil];
        return;
    }
    if (!install(web)) {
        NSLog(@"Skipped node navigation: beforeunload protection unavailable");
        return;
    }
    NSUInteger generation = beginRequest(web);
    NSMutableArray *requests = objc_getAssociatedObject(web, &smokeKey);
    if (requests) {
        [requests addObject:js];
        return;
    }
    __weak WKWebView *weakWeb = web;
    [web evaluateJavaScript:js completionHandler:^(__unused id result, NSError *error) {
        evaluated(weakWeb, generation, error != nil, ^(dispatch_block_t expire) {
            // Exclude slow canvas wake-up. Commit or failure normally closes
            // the guard first. Allow 15s for unload handlers after JS returns
            // while limiting interference if WebKit sends no terminal event.
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC), dispatch_get_main_queue(), expire);
        });
    }];
}

@interface FPNodeTestDelegate : NSObject <WKNavigationDelegate>
@property(nonatomic) NSUInteger calls;
@end
@implementation FPNodeTestDelegate
- (void)webView:(WKWebView *)web didFailNavigation:(__unused WKNavigation *)nav withError:(__unused NSError *)error {
    if (guardFor(web).open) self.calls++;
}
@end

// Exercise the same callbacks without a run loop or a real webview.
int fp_node_check_lifetime(void) {
    @autoreleasepool {
        WKWebView *web = (id)[NSObject new];
        __block dispatch_block_t timeout = nil;
        void (^schedule)(dispatch_block_t) = ^(dispatch_block_t block) { timeout = block; };
        if (!shouldLeave(web, YES)) return 0;
        NSUInteger a = beginRequest(web);
        if (timeout || !shouldLeave(web, NO) || !guardFor(web).open) return 0;
        evaluated(web, a, NO, schedule);
        if (!timeout) return 0;
        beginRequest(web);
        timeout();
        evaluated(web, a, YES, schedule);
        // A's late main-frame confirmation after B must still cancel.
        if (shouldLeave(web, YES) || guardFor(web).open || !shouldLeave(web, YES)) return 0;

        beginRequest(web);
        fp_node_started((__bridge void *)web);
        if (!shouldLeave(web, YES)) return 0;
        evaluated(web, beginRequest(web), YES, schedule);
        if (guardFor(web).open) return 0;
        evaluated(web, beginRequest(web), NO, schedule);
        timeout();
        if (guardFor(web).open) return 0;

        FPNodeTestDelegate *delegate = [FPNodeTestDelegate new];
        SEL provisional = @selector(webView:didFailProvisionalNavigation:withError:);
        SEL failure = @selector(webView:didFailNavigation:withError:);
        if (!observeFailure(delegate.class, provisional) || !observeFailure(delegate.class, failure) ||
            !observeFailure(delegate.class, failure)) return 0;
        NSError *error = [NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorCancelled userInfo:nil];
        beginRequest(web);
        [delegate webView:web didFailProvisionalNavigation:nil withError:error];
        if (guardFor(web).open) return 0;
        beginRequest(web);
        [delegate webView:web didFailNavigation:nil withError:error];
        return delegate.calls == 1 && !guardFor(web).open;
    }
}

@interface FPNodeMainFrame : NSObject
@end
@implementation FPNodeMainFrame
- (BOOL)isMainFrame { return YES; }
@end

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
