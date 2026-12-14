#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>

typedef void (*FPCommand)(const char *, const char *);
static char toolbarKey;

static NSString *local(NSString *en, NSString *ko) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"] ? ko : en;
}

@interface FPDesktop : NSObject <NSToolbarDelegate>
@property(copy) NSString *source;
@property(assign) FPCommand send;
@property(weak) NSWindow *window;
@property(strong) NSVisualEffectView *home;
@property(strong) id outsideClick;
@property(strong) NSStackView *list;
@end

@implementation FPDesktop
- (NSArray *)toolbarDefaultItemIdentifiers:(NSToolbar *)toolbar {
    return @[@"home", @"back", @"forward", NSToolbarFlexibleSpaceItemIdentifier,
             @"find", @"paste-link", @"new-tab"];
}
- (NSArray *)toolbarAllowedItemIdentifiers:(NSToolbar *)toolbar {
    return [self toolbarDefaultItemIdentifiers:toolbar];
}
- (NSToolbarItem *)toolbar:(NSToolbar *)toolbar itemForItemIdentifier:(NSString *)key
 willBeInsertedIntoToolbar:(BOOL)flag {
    NSDictionary *specs = @{
        @"home": @[@"house.fill",local(@"Home",@"홈"),@"⌘⇧H"],
        @"back": @[@"chevron.left",local(@"Back",@"뒤로"),@"⌘["],
        @"forward": @[@"chevron.right",local(@"Forward",@"앞으로"),@"⌘]"],
        @"find": @[@"magnifyingglass",local(@"Find Tab",@"탭 검색"),@"⌘⇧A"],
        @"paste-link": @[@"link",local(@"Open Copied Link",@"복사한 링크 열기"),@"⌘⇧O"],
        @"new-tab": @[@"plus",local(@"New Tab",@"새 탭"),@"⌘T"]
    };
    NSArray *spec=specs[key];
    if (!spec) return nil;
    NSToolbarItem *item=[[NSToolbarItem alloc] initWithItemIdentifier:key];
    item.label=spec[1];
    item.toolTip=[NSString stringWithFormat:@"%@  %@",spec[1],spec[2]];
    if (@available(macOS 11.0,*)) item.image=[NSImage imageWithSystemSymbolName:spec[0] accessibilityDescription:spec[1]];
    item.target=self;
    item.action=@selector(invoke:);
    return item;
}
- (void)invoke:(NSToolbarItem *)item {
    self.send(self.source.UTF8String,item.itemIdentifier.UTF8String);
}
- (void)choose:(NSButton *)button {
    NSString *command=button.identifier;
    [self dismiss];
    [self.window makeKeyAndOrderFront:nil];
    self.send(self.source.UTF8String,command.UTF8String);
}
- (void)heading:(NSString *)text {
    NSTextField *heading=[NSTextField labelWithString:text];
    heading.font=[NSFont systemFontOfSize:11 weight:NSFontWeightSemibold];
    heading.textColor=NSColor.secondaryLabelColor;
    [self.list addArrangedSubview:heading];
    [heading.heightAnchor constraintEqualToConstant:24].active=YES;
}
- (void)row:(NSString *)name key:(NSString *)key icon:(NSString *)icon {
    NSButton *button=[NSButton buttonWithTitle:name target:self action:@selector(choose:)];
    button.identifier=key;
    button.toolTip=name;
    button.bordered=NO;
    button.alignment=NSTextAlignmentLeft;
    button.font=[NSFont systemFontOfSize:13 weight:NSFontWeightMedium];
    button.lineBreakMode=NSLineBreakByTruncatingMiddle;
    button.imagePosition=NSImageLeft;
    if (@available(macOS 11.0,*)) {
        button.image=[NSImage imageWithSystemSymbolName:icon accessibilityDescription:nil];
        button.contentTintColor=NSColor.labelColor;
    }
    [self.list addArrangedSubview:button];
    [button.widthAnchor constraintEqualToConstant:310].active=YES;
    [button.heightAnchor constraintEqualToConstant:28].active=YES;
}
- (void)begin {
    self.list=[NSStackView new];
    self.list.orientation=NSUserInterfaceLayoutOrientationVertical;
    self.list.alignment=NSLayoutAttributeLeading;
    self.list.spacing=3;
    self.list.edgeInsets=NSEdgeInsetsMake(10,16,12,16);
    [self row:local(@"Files",@"파일") key:@"files" icon:@"folder"];
    [self row:local(@"Open Copied Link",@"복사한 링크 열기") key:@"paste-link" icon:@"link"];
}
- (void)present {
    NSSize size=self.list.fittingSize;
    self.list.frame=NSMakeRect(0,0,346,size.height);
    NSScrollView *scroll=[[NSScrollView alloc] initWithFrame:NSMakeRect(0,0,346,MIN(450,size.height))];
    scroll.drawsBackground=NO;
    scroll.hasVerticalScroller=YES;
    scroll.documentView=self.list;
    [self.list scrollPoint:NSMakePoint(0,self.list.isFlipped ? 0 : size.height)];
    NSView *container=self.window.contentView;
    CGFloat height=NSHeight(scroll.frame);
    CGFloat y=container.isFlipped ? 10 : NSHeight(container.bounds)-height-10;
    NSRect frame=NSMakeRect(12,y,NSWidth(scroll.frame),height);
    self.home=[[NSVisualEffectView alloc] initWithFrame:frame];
    self.home.material=NSVisualEffectMaterialPopover;
    self.home.blendingMode=NSVisualEffectBlendingModeWithinWindow;
    self.home.state=NSVisualEffectStateActive;
    self.home.wantsLayer=YES;
    self.home.layer.cornerRadius=12;
    self.home.layer.masksToBounds=YES;
    self.home.layer.borderWidth=1;
    self.home.layer.borderColor=NSColor.separatorColor.CGColor;
    self.home.autoresizingMask=NSViewMaxXMargin | (container.isFlipped ? NSViewMaxYMargin : NSViewMinYMargin);
    [self.home addSubview:scroll];
    [container addSubview:self.home positioned:NSWindowAbove relativeTo:nil];
    // WebKit may take keyboard focus while loading. Dismiss only on an
    // explicit click outside the panel or Escape.
    __weak FPDesktop *weakSelf=self;
    self.outsideClick=[NSEvent addLocalMonitorForEventsMatchingMask:
        (NSEventMaskLeftMouseDown|NSEventMaskRightMouseDown|NSEventMaskKeyDown)
        handler:^NSEvent *(NSEvent *event) {
            FPDesktop *owner=weakSelf;
            if (!owner.home.superview) return event;
            if (event.type == NSEventTypeKeyDown) {
                if (event.keyCode != 53) return event;
                [owner dismiss];
                return nil;
            }
            if (event.window!=owner.window ||
                !NSPointInRect([owner.home convertPoint:event.locationInWindow fromView:nil],owner.home.bounds))
                [owner dismiss];
            return event;
        }];
}
- (void)dismiss {
    if (self.outsideClick) [NSEvent removeMonitor:self.outsideClick];
    self.outsideClick=nil;
    [self.home removeFromSuperview];
    self.home=nil;
}
- (void)dealloc {
    if (_outsideClick) [NSEvent removeMonitor:_outsideClick];
}
@end

void fp_install(void *raw,const char *source,FPCommand send) {
    NSWindow *window=(__bridge NSWindow *)raw;
    FPDesktop *desktop=[FPDesktop new];
    desktop.source=[NSString stringWithUTF8String:source];
    desktop.window=window;
    desktop.send=send;
    objc_setAssociatedObject(window,&toolbarKey,desktop,OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    NSToolbar *bar=[[NSToolbar alloc] initWithIdentifier:@"figma-plus.desktop"];
    bar.delegate=desktop;
    bar.displayMode=NSToolbarDisplayModeIconOnly;
    window.toolbar=bar;
    if (@available(macOS 11.0,*)) window.toolbarStyle=NSWindowToolbarStyleUnifiedCompact;
}

static FPDesktop *controller(void *raw) {
    return objc_getAssociatedObject((__bridge NSWindow *)raw,&toolbarKey);
}

int fp_begin_home(void *raw) {
    FPDesktop *desktop=controller(raw);
    if (!desktop) return 0;
    if (desktop.home.superview) { [desktop dismiss]; return 0; }

    [desktop begin];
    return 1;
}
void fp_row(void *raw,int group,const char *name,const char *key) {
    FPDesktop *desktop=controller(raw);
    if (!name) {
        NSArray *headings=@[local(@"Pinned",@"고정한 탭"),local(@"Open Tabs",@"열린 탭"),local(@"Recently Closed",@"최근 닫은 문서")];
        [desktop heading:headings[group]];
    } else {
        NSArray *icons=@[@"pin.fill",@"rectangle.on.rectangle",@"clock"];
        [desktop row:[NSString stringWithUTF8String:name] key:[NSString stringWithUTF8String:key] icon:icons[group]];
    }
}
void fp_show_home(void *raw) { [controller(raw) present]; }
int fp_check_home(void *raw) {
    FPDesktop *d=controller(raw);
    NSLog(@"Home toolbar=%lu rows=%lu shown=%d visible=%d height=%g attached=%d", (unsigned long)d.window.toolbar.items.count,(unsigned long)d.list.arrangedSubviews.count,!d.home.hidden,d.window.visible, NSHeight(d.home.frame),d.home.window==d.window);
    NSView *hit=[d.window.contentView hitTest:[d.home convertPoint:NSMakePoint(140,50) toView:d.window.contentView.superview]];
    if (![hit isDescendantOf:d.home]) return 0;
    return d.window.toolbar.items.count>=6 && d.list.arrangedSubviews.count>=5 && !d.home.hidden && NSHeight(d.home.frame)>100 && d.home.window==d.window;
}


// Skip unloaded tab placeholders and never traverse to a different origin.
void fp_history(void *raw, int forward) {
    WKWebView *web=(__bridge WKWebView *)raw;
    WKBackForwardList *history=web.backForwardList;
    NSInteger delta=forward ? 1 : -1;
    for (NSInteger offset=delta; ; offset+=delta) {
        WKBackForwardListItem *item=[history itemAtIndex:offset];
        if (!item) { NSBeep(); return; }
        if ([item.URL.absoluteString isEqualToString:@"about:blank"]) continue;
        NSURL *url=item.URL;
        if ([url.scheme isEqualToString:@"https"] &&
            ([url.host isEqualToString:@"www.figma.com"] || [url.host isEqualToString:@"figma.com"]) &&
            (!url.port || url.port.integerValue==443) && !url.user && !url.password) {
            [web goToBackForwardListItem:item];
        } else NSBeep();
        return;
    }
}
