#import <WebKit/WebKit.h>

@interface FPCell : NSButton
@property(copy) NSString *key;
@property(copy) NSString *name,*alias,*captionHint;
@property(copy) NSString *symbol;
@property(copy) NSString *ram;
@property(strong) FPGroupHeader *group;
@property NSInteger tintIndex,warning;
@property BOOL selectedTab;
@property(nonatomic) BOOL hovering;
@property(strong) NSButton *closeButton;
@property(strong) NSTrackingArea *tracking;
@end

// Main-thread only. Each request owns a token so late callbacks cannot
// resurrect a closed tab or overwrite a newer capture.
static NSMutableDictionary<NSString *,NSImage *> *snapshots;
static NSMutableDictionary<NSString *,NSObject *> *pendingSnapshots;
static NSMutableOrderedSet<NSString *> *captureOrder;
static void refreshPreview(NSString *key);

// Tabs > Tab Previews. Off means no hover panel, no captures and no stored
// images, so a shared screen never shows another document.
static NSString *const previewsOffKey=@"FPDisableTabPreviews";
static BOOL previewsOff;

// A preview replaces the tooltip only while it can appear.
static BOOL previewSuppressesTip(BOOL hovering, BOOL selected) {
    return hovering && !selected && !previewsOff;
}

static NSObject *beginSnapshot(NSString *key) {
    if (!pendingSnapshots) {
        pendingSnapshots=[NSMutableDictionary new];
        snapshots=[NSMutableDictionary new];
        captureOrder=[NSMutableOrderedSet new];
    }
    NSObject *token=[NSObject new];
    pendingSnapshots[key]=token;
    return token;
}

static void finishSnapshot(NSString *key,NSObject *token,NSImage *image) {
    if (pendingSnapshots[key]!=token) return;
    [pendingSnapshots removeObjectForKey:key];
    if (!image) return;
    [captureOrder removeObject:key];
    [captureOrder addObject:key];
    snapshots[key]=image;
    if (captureOrder.count>40) {
        NSString *oldest=captureOrder.firstObject;
        [snapshots removeObjectForKey:oldest];
        [captureOrder removeObjectAtIndex:0];
        refreshPreview(oldest);
    }
    refreshPreview(key);
}

static void dismissPreview(void);
static __weak FPCell *previewCell;

static void forgetSnapshot(NSString *key) {
    if ([previewCell.key isEqual:key]) dismissPreview();
    [pendingSnapshots removeObjectForKey:key];
    [snapshots removeObjectForKey:key];
    [captureOrder removeObject:key];
}

void fp_forget_preview(const char *raw) {
    NSString *key=[NSString stringWithUTF8String:raw];
    if (NSThread.isMainThread) forgetSnapshot(key);
    else dispatch_async(dispatch_get_main_queue(),^{ forgetSnapshot(key); });
}

extern bool fp_preview_current(const char *key,const char *label);

static BOOL periodicTarget(BOOL active,BOOL visible,BOOL minimized,BOOL hidden) {
    return active && visible && !minimized && !hidden;
}

static BOOL previewAddress(NSURL *url) {
    return url.absoluteString.length && ![url.absoluteString isEqual:@"about:blank"];
}

static void completePreview(NSString *key,NSString *label,NSObject *token,NSURL *url,NSImage *image) {
    BOOL valid=image && previewAddress(url) && fp_preview_current(key.UTF8String,label.UTF8String);
    finishSnapshot(key,token,valid ? image : nil);
}

void fp_capture_preview(const char *raw,const char *renderer,void *ptr,bool periodic) {
    if (previewsOff) return;
    WKWebView *web=(__bridge WKWebView *)ptr;
    if (periodic && !periodicTarget(NSApp.active,web.window.visible,web.window.miniaturized,
                                    web.hiddenOrHasHiddenAncestor)) return;
    NSSize size=web.bounds.size;
    if (size.width<=0 || size.height<=0 || !previewAddress(web.URL)) return;
    NSString *key=[NSString stringWithUTF8String:raw];
    NSString *label=[NSString stringWithUTF8String:renderer];
    __weak WKWebView *source=web;
    NSObject *token=beginSnapshot(key);
    WKSnapshotConfiguration *config=[WKSnapshotConfiguration new];
    config.snapshotWidth=@(MIN(320.,180.*size.width/size.height));
    config.afterScreenUpdates=NO;
    [web takeSnapshotWithConfiguration:config completionHandler:^(NSImage *image,NSError *error) {
        completePreview(key,label,token,source.URL,error ? nil : image);
    }];
}
