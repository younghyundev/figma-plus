// Included after alias.h to share title normalization and localization.
static NSPanel *previewPanel;
static NSTimer *previewTimer;
static id previewMonitor,previewObserver;
static NSTimeInterval previewExit;
// Cells whose tooltip a pending or visible preview replaced.
static NSHashTable<FPCell *> *quietCells;

static NSArray<NSString *> *previewLines(FPCell *cell) {
    NSString *name=fp_alias_file_name(cell.name);
    NSString *status;
    if ([cell.ram isEqual:@"◌"]) status=localized(@"Deep sleep",@"깊은 절전");
    else if ([cell.ram isEqual:@"⚠"]) status=localized(@"Tab crashed",@"탭 충돌");
    else status=[@"RAM · " stringByAppendingString:cell.ram ?: @"—"];
    if (cell.warning) status=[status stringByAppendingFormat:
        localized(@" · %ld GiB warning",@" · %ld GiB 경고"),(long)cell.warning];
    return @[cell.alias ? aliasEditorValue(cell.name,cell.alias) : name,cell.alias ? name : @"",status];
}

static NSPanel *makePreviewPanel(void) {
    NSPanel *panel=[[NSPanel alloc] initWithContentRect:NSMakeRect(0,0,267,200)
        styleMask:NSWindowStyleMaskBorderless|NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    panel.ignoresMouseEvents=YES;
    panel.opaque=NO;
    panel.backgroundColor=NSColor.clearColor;
    panel.hasShadow=YES;
    panel.floatingPanel=NO;
    return panel;
}

static BOOL checkPreviewPanel(void) {
    NSPanel *panel=makePreviewPanel();
    return panel.contentView && panel.ignoresMouseEvents && !panel.canBecomeKeyWindow;
}

static NSTextField *previewText(NSString *text,CGFloat y,BOOL primary) {
    NSTextField *label=[NSTextField labelWithString:text];
    label.frame=NSMakeRect(10,y,247,16);
    label.font=[NSFont systemFontOfSize:11 weight:primary ? NSFontWeightMedium : NSFontWeightRegular];
    label.textColor=primary ? NSColor.labelColor : NSColor.secondaryLabelColor;
    label.lineBreakMode=NSLineBreakByTruncatingTail;
    label.usesSingleLineMode=YES;
    return label;
}

static void dismissPreview(void) {
    [previewTimer invalidate];
    previewTimer=nil;
    if (previewMonitor) [NSEvent removeMonitor:previewMonitor];
    if (previewObserver) [NSNotificationCenter.defaultCenter removeObserver:previewObserver];
    previewMonitor=nil;
    previewObserver=nil;
    [previewPanel.parentWindow removeChildWindow:previewPanel];
    [previewPanel orderOut:nil];
    previewPanel=nil;
    previewCell=nil;
    previewExit=0;
}

static void showPreview(void) {
    FPCell *cell=previewCell;
    NSWindow *window=cell.window;
    if (previewsOff || !window.isVisible || cell.selectedTab || cell.hiddenOrHasHiddenAncestor ||
        NSIsEmptyRect(cell.visibleRect)) {
        dismissPreview();
        return;
    }
    NSArray *lines=previewLines(cell);
    BOOL alias=cell.alias!=nil;
    CGFloat height=alias ? 211 : 195;
    NSRect tab=[window convertRectToScreen:[cell convertRect:cell.visibleRect toView:nil]];
    NSRect screen=(window.screen ?: NSScreen.mainScreen).visibleFrame;
    CGFloat x=MAX(NSMinX(screen),MIN(NSMinX(tab)-1,NSMaxX(screen)-272));
    CGFloat y=MAX(NSMinY(screen),NSMinY(tab)-4-height);
    if (!previewPanel) previewPanel=makePreviewPanel();
    [previewPanel setFrame:NSMakeRect(x,y,267,height) display:NO];
    NSBox *box=[[NSBox alloc] initWithFrame:NSMakeRect(0,0,267,height)];
    box.boxType=NSBoxCustom;
    box.titlePosition=NSNoTitle;
    box.contentViewMargins=NSZeroSize;
    box.fillColor=NSColor.windowBackgroundColor;
    box.borderColor=NSColor.separatorColor;
    box.borderWidth=.5;
    box.cornerRadius=13;
    previewPanel.contentView=box;
    NSView *body=box.contentView;
    NSRect area=NSMakeRect(8,height-149,251,141);
    NSImage *image=snapshots[cell.key];
    if (image) {
        NSImageView *view=[NSImageView imageViewWithImage:image];
        view.imageScaling=NSImageScaleProportionallyUpOrDown;
        view.frame=area;
        view.wantsLayer=YES;
        view.layer.cornerRadius=8;
        view.layer.masksToBounds=YES;
        [body addSubview:view];
    } else {
        NSTextField *empty=previewText(localized(@"No preview",@"미리보기 없음"),NSMidY(area)-8,NO);
        empty.alignment=NSTextAlignmentCenter;
        [body addSubview:empty];
    }
    [body addSubview:previewText(lines[0],alias ? 40 : 24,YES)];
    if (alias) [body addSubview:previewText(lines[1],24,NO)];
    [body addSubview:previewText(lines[2],8,NO)];
    if (!previewPanel.parentWindow) [window addChildWindow:previewPanel ordered:NSWindowAbove];
}

static void refreshPreview(NSString *key) {
    if (previewPanel && [previewCell.key isEqual:key]) showPreview();
}

static void previewHover(FPCell *cell,BOOL entered) {
    BOOL eligible=previewSuppressesTip(entered,cell.selectedTab);
    cell.toolTip=eligible ? nil : cell.captionHint;
    cell.closeButton.toolTip=eligible ? nil : @"Close tab";
    if (!quietCells) quietCells=[NSHashTable weakObjectsHashTable];
    if (eligible) [quietCells addObject:cell];
    else [quietCells removeObject:cell];
    if (!eligible) {
        if (previewCell==cell) {
            BOOL visible=previewPanel.isVisible;
            dismissPreview();
            if (!entered && visible) previewExit=NSProcessInfo.processInfo.systemUptime;
        }
        return;
    }
    // AppKit can deliver adjacent enter/exit events in either order.
    BOOL immediate=previewPanel.isVisible || NSProcessInfo.processInfo.systemUptime-previewExit<.1;
    dismissPreview();
    if (!cell.window || NSEvent.pressedMouseButtons) return;
    previewCell=cell;
    previewObserver=[NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidResignKeyNotification
        object:cell.window queue:nil usingBlock:^(__unused NSNotification *note){ dismissPreview(); }];
    previewMonitor=[NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown |
        NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown | NSEventMaskLeftMouseDragged |
        NSEventMaskScrollWheel | NSEventMaskKeyDown handler:^NSEvent *(NSEvent *event){
            dismissPreview();
            return event;
        }];
    if (immediate) showPreview();
    else previewTimer=[NSTimer scheduledTimerWithTimeInterval:.6 repeats:NO block:^(__unused NSTimer *timer){
        showPreview();
    }];
}

// Main thread. Turning previews off closes the panel, restores tooltips and
// drops every image and pending capture; turning them on starts afresh.
bool fp_saved_tab_previews(void) {
    return ![NSUserDefaults.standardUserDefaults boolForKey:previewsOffKey];
}

bool fp_tab_previews(void) { return !previewsOff; }

void fp_set_tab_previews(bool enabled, bool persist) {
    if (persist) [NSUserDefaults.standardUserDefaults setBool:!enabled forKey:previewsOffKey];
    previewsOff=!enabled;
    if (enabled) return;
    for (FPCell *cell in quietCells.allObjects) {
        cell.toolTip=cell.captionHint;
        cell.closeButton.toolTip=@"Close tab";
    }
    [quietCells removeAllObjects];
    dismissPreview();
    [pendingSnapshots removeAllObjects];
    [snapshots removeAllObjects];
    [captureOrder removeAllObjects];
}

size_t fp_preview_count(void) { return snapshots.count+pendingSnapshots.count; }

// Smoke only: a stored image that turning previews off must remove.
void fp_preview_seed(const char *key) {
    NSString *name=@(key);
    finishSnapshot(name,beginSnapshot(name),[[NSImage alloc] initWithSize:NSMakeSize(4,4)]);
}

// Stands in for WKWebView in tests and counts snapshot requests.
@interface FPPreviewProbe : NSObject
@property NSInteger requests;
@end
@implementation FPPreviewProbe
- (NSRect)bounds { return NSMakeRect(0,0,320,180); }
- (NSURL *)URL { return [NSURL URLWithString:@"https://www.figma.com/design/A"]; }
- (NSWindow *)window { return nil; }
- (BOOL)isHiddenOrHasHiddenAncestor { return NO; }
- (void)takeSnapshotWithConfiguration:(WKSnapshotConfiguration *)config
    completionHandler:(void (^)(NSImage *,NSError *))done { self.requests++; }
@end

// Needs no window; never persists.
int fp_test_tab_previews(void) {
    @autoreleasepool {
        BOOL was=previewsOff;
        NSImage *image=[[NSImage alloc] initWithSize:NSMakeSize(4,4)];
        FPPreviewProbe *web=[FPPreviewProbe new];
        fp_set_tab_previews(true,false);
        finishSnapshot(@"a",beginSnapshot(@"a"),image);
        NSObject *late=beginSnapshot(@"b");
        fp_capture_preview("c","live",(__bridge void *)web,false);
        if (snapshots.count!=1 || pendingSnapshots.count!=2 || web.requests!=1) return 1;
        if (!previewSuppressesTip(YES,NO) || previewSuppressesTip(YES,YES) || previewSuppressesTip(NO,NO)) return 2;
        fp_set_tab_previews(false,false);
        if (fp_preview_count() || captureOrder.count) return 3;
        finishSnapshot(@"b",late,image);
        if (snapshots.count) return 4;
        fp_capture_preview("c","live",(__bridge void *)web,false);
        fp_capture_preview("c","live",(__bridge void *)web,true);
        if (web.requests!=1 || pendingSnapshots.count) return 5;
        if (previewSuppressesTip(YES,NO) || fp_tab_previews()) return 6;
        fp_set_tab_previews(true,false);
        fp_capture_preview("c","live",(__bridge void *)web,false);
        if (web.requests!=2 || !fp_tab_previews() || !previewSuppressesTip(YES,NO)) return 7;
        [pendingSnapshots removeAllObjects];
        previewsOff=was;
        return 0;
    }
}
