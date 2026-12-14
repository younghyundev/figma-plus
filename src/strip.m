#import "strip.h"

static NSColor *gray(CGFloat light, CGFloat dark) {
    BOOL night = [[NSAppearance.currentDrawingAppearance bestMatchFromAppearancesWithNames:
        @[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]] isEqualToString:NSAppearanceNameDarkAqua];
    return [NSColor colorWithWhite:(night ? dark : light)/255. alpha:1];
}
static void fill(NSRect rect, NSColor *color) {
    [color setFill]; NSRectFill(rect);
}
static void separator(CGFloat x) {
    fill(NSMakeRect(x,0,1,38),gray(219,64));
}
static NSButton *control(NSString *symbol,NSString *hint,id target,SEL selector) {
    NSButton *b=[NSButton buttonWithTitle:@"" target:target action:selector];
    b.bordered=NO;
    b.toolTip=hint;
    b.accessibilityLabel=hint;
    if (@available(macOS 11,*)) {
        b.image=[NSImage imageWithSystemSymbolName:symbol accessibilityDescription:hint];
        b.imagePosition=NSImageOnly;
        b.imageScaling=NSImageScaleProportionallyDown;
    } else b.title=hint;
    b.contentTintColor=NSColor.labelColor;
    return b;
}

@class FPCell;
@interface FPStrip (Reorder)
- (void)dragCell:(FPCell *)cell event:(NSEvent *)event;
@end

@interface FPCell : NSButton
@property(copy) NSString *key;
@property(copy) NSString *name;
@property(copy) NSString *symbol;
@property(copy) NSString *ram;
@property BOOL selectedTab;
@property BOOL hovering;
@property(strong) NSButton *closeButton;
@property(strong) NSTrackingArea *tracking;
@end
@implementation FPCell
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (_tracking) [self removeTrackingArea:_tracking];
    _tracking=[[NSTrackingArea alloc] initWithRect:NSZeroRect
        options:NSTrackingActiveInKeyWindow|NSTrackingInVisibleRect|NSTrackingMouseEnteredAndExited
        owner:self userInfo:nil];
    [self addTrackingArea:_tracking];
}
- (void)mouseEntered:(NSEvent *)event { self.hovering=YES; self.needsDisplay=YES; self.closeButton.hidden=NO; }
- (void)mouseExited:(NSEvent *)event { self.hovering=NO; self.needsDisplay=YES; self.closeButton.hidden=!self.selectedTab; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (void)mouseDown:(NSEvent *)event {
    if (event.modifierFlags & NSEventModifierFlagControl) {
        [NSMenu popUpContextMenu:self.menu withEvent:event forView:self];
        return;
    }
    [(FPStrip *)self.target dragCell:self event:event];
}
- (void)drawRect:(NSRect)dirty {
    CGFloat width=NSWidth(self.bounds);
    fill(self.bounds,self.selectedTab ? gray(255,44) : self.hovering ? gray(230,55) : gray(240,30));
    separator(width-1);
    if (!self.selectedTab) fill(NSMakeRect(0,37,width,1),gray(219,64));
    NSMutableParagraphStyle *style=[NSMutableParagraphStyle new];
    style.lineBreakMode=NSLineBreakByTruncatingTail;
    NSColor *ink=self.selectedTab || self.hovering ? NSColor.labelColor : NSColor.secondaryLabelColor;
    NSDictionary *font=@{NSFontAttributeName:[NSFont systemFontOfSize:12 weight:NSFontWeightMedium],
                         NSForegroundColorAttributeName:ink, NSParagraphStyleAttributeName:style};
    NSDictionary *small=@{NSFontAttributeName:[NSFont monospacedDigitSystemFontOfSize:10 weight:NSFontWeightRegular],
                           NSForegroundColorAttributeName:NSColor.secondaryLabelColor};
    NSDictionary *colors=@{@"◆":NSColor.systemBlueColor,@"✳":NSColor.systemPurpleColor,@"▤":NSColor.systemOrangeColor};
    NSString *icon=self.symbol.length ? self.symbol : @"▱";
    [icon drawAtPoint:NSMakePoint(10,10) withAttributes:@{NSFontAttributeName:[NSFont systemFontOfSize:14],
        NSForegroundColorAttributeName:colors[icon] ?: ink}];
    CGFloat right=width-27, rw=ceil([self.ram sizeWithAttributes:small].width);
    [self.ram drawAtPoint:NSMakePoint(right-rw,13) withAttributes:small];
    NSString *display=self.name;
    for (NSString *suffix in @[@" – Figma",@" - Figma",@" | Figma"]) {
        if ([display hasSuffix:suffix]) display=[display substringToIndex:display.length-suffix.length];
    }
    [display drawInRect:NSMakeRect(30,11,MAX(1,right-rw-36),16) withAttributes:font];
}
@end

@interface FPTabScroller : NSScrollView
@end
@implementation FPTabScroller
- (NSView *)hitTest:(NSPoint)point {
    if (!self.hidden && NSPointInRect(point,self.frame)) {
        NSPoint local=[self.documentView convertPoint:point fromView:self.superview];
        for (FPCell *cell in self.documentView.subviews) {
            if (![cell isKindOfClass:FPCell.class] || !NSPointInRect(local,cell.frame)) continue;
            NSPoint inner=[cell convertPoint:local fromView:self.documentView];
            if (!cell.closeButton.hidden && NSPointInRect(inner,cell.closeButton.frame))
                return cell.closeButton;
            return cell;
        }
    }
    return [super hitTest:point];
}
@end

@interface FPStrip ()
@property(strong) NSButton *home,*plus,*options;
@property(strong) NSScrollView *scroll;
@property(strong) NSMutableArray<FPCell *> *cells;
@property(copy) NSString *active;
@property BOOL reveal;
@end
@implementation FPStrip
- (instancetype)initWithFrame:(NSRect)frame {
    if (!(self=[super initWithFrame:frame])) return nil;
    _cells=[NSMutableArray new];
    _home=control(@"house",@"Home   ⌘⇧H",self,@selector(run:));
    _home.identifier=@"home";
    _plus=control(@"plus",@"New tab   ⌘T",self,@selector(run:));
    _plus.identifier=@"new-tab";
    _options=control(@"chevron.down",@"Tab options",self,@selector(optionsMenu:));
    _scroll=[FPTabScroller new];
    _scroll.drawsBackground=NO;
    _scroll.documentView=[NSView new];
    _scroll.horizontalScrollElasticity=NSScrollElasticityNone;
    for (NSView *v in @[_home,_scroll,_plus,_options]) [self addSubview:v];
    return self;
}
- (void)drawRect:(NSRect)dirty {
    fill(self.bounds,gray(240,30));
    fill(NSMakeRect(0,0,NSWidth(self.bounds),1),gray(219,64));
    separator(79); separator(119); separator(NSWidth(self.bounds)-40);
}
- (void)mouseDown:(NSEvent *)event {
    if (event.clickCount==2) [self.window performZoom:nil];
    else [self.window performWindowDragWithEvent:event];
}
- (void)dragCell:(FPCell *)cell event:(NSEvent *)down {
    self.invoke(cell.identifier);
    CGFloat x=down.locationInWindow.x;
    while (self.window) {
        NSEvent *e=[self.window nextEventMatchingMask:NSEventMaskLeftMouseDragged|NSEventMaskLeftMouseUp];
        if (!e || e.type==NSEventTypeLeftMouseUp) break;
        if (fabs(e.locationInWindow.x-x)<4) continue;
        [self.scroll.documentView autoscroll:e];
        CGFloat pos=[self.scroll.documentView convertPoint:e.locationInWindow fromView:nil].x;
        NSUInteger index=MIN(self.cells.count-1, (NSUInteger)MAX(0,floor(pos/MAX(1,NSWidth(cell.frame)))));
        NSUInteger from=[self.cells indexOfObjectIdenticalTo:cell];
        if (from==NSNotFound || from==index) continue;
        [self.cells removeObjectAtIndex:from];
        [self.cells insertObject:cell atIndex:index];
        self.invoke([NSString stringWithFormat:@"move/%@/%lu",cell.key,(unsigned long)index]);
        self.needsLayout=YES;
        [self layoutSubtreeIfNeeded];
    }
}
- (void)alignLights {
    if (!self.window || (self.window.styleMask & NSWindowStyleMaskFullScreen)) return;
    for (NSInteger i=0;i<3;++i) {
        NSButton *b=[self.window standardWindowButton:NSWindowCloseButton+i];
        if (!b.superview) continue;
        NSPoint center=[self convertPoint:NSMakePoint(20+20*i,19) toView:b.superview];
        NSPoint origin=NSMakePoint(round(center.x-NSWidth(b.frame)/2),round(center.y-NSHeight(b.frame)/2));
        if (!NSEqualPoints(b.frame.origin,origin)) [b setFrameOrigin:origin];
    }
}
- (void)viewDidMoveToWindow {
    [super viewDidMoveToWindow];
    [self alignLights];
    dispatch_async(dispatch_get_main_queue(), ^{ [self alignLights]; });
}
- (void)run:(NSButton *)button {self.invoke(button.identifier);}
- (void)menuAction:(NSMenuItem *)item {self.invoke(item.representedObject);}
- (void)add:(NSMenu *)menu text:(NSString *)title command:(NSString *)command {
    NSMenuItem *item=[menu addItemWithTitle:title action:@selector(menuAction:) keyEquivalent:@""];
    item.target=self; item.representedObject=command;
}
- (void)optionsMenu:(NSButton *)button {
    NSMenu *menu=[NSMenu new];
    [self add:menu text:@"Find Tab…    ⌘⇧A" command:@"find"];
    for (FPCell *cell in self.cells) {
        [self add:menu text:cell.name command:cell.identifier];
        menu.itemArray.lastObject.state=cell.selectedTab ? NSControlStateValueOn : NSControlStateValueOff;
    }
    [menu addItem:NSMenuItem.separatorItem];
    [self add:menu text:@"Back    ⌘[" command:@"back"];
    [self add:menu text:@"Forward    ⌘]" command:@"forward"];
    [self add:menu text:@"Open Copied Link    ⌘⇧O" command:@"paste-link"];
    [self add:menu text:@"Reopen Closed Tab    ⌘⇧T" command:@"reopen"];
    [self add:menu text:@"Tab Memory    ⌘⇧M" command:@"memory"];
    [menu popUpMenuPositioningItem:nil atLocation:NSMakePoint(0,0) inView:button];
}
- (FPCell *)lookup:(NSString *)key {
    for (FPCell *cell in self.cells) if ([cell.key isEqual:key]) return cell;
    return nil;
}
- (void)update:(NSString *)key title:(NSString *)title icon:(NSString *)symbol
           ram:(NSString *)ram active:(BOOL)active {
    FPCell *c=[self lookup:key];
    if (!c) {
        c=[FPCell new]; c.key=key; c.ram=@"—"; c.bordered=NO;
        c.target=self; c.action=@selector(run:);
        c.identifier=[@"switch/" stringByAppendingString:key];
        c.closeButton=control(@"xmark",@"Close tab",self,@selector(run:));
        c.closeButton.identifier=[@"close/" stringByAppendingString:key];
        c.closeButton.controlSize=NSControlSizeSmall;
        [c addSubview:c.closeButton];
        NSMenu *menu=[NSMenu new];
        [self add:menu text:@"Pin or Unpin" command:[@"pin/" stringByAppendingString:key]];
        [self add:menu text:@"Sleep or Wake…" command:[@"sleep/" stringByAppendingString:key]];
        [self add:menu text:@"Close Tab" command:c.closeButton.identifier];
        c.menu=menu;
        [self.cells addObject:c];
        [self.scroll.documentView addSubview:c];
        self.needsLayout=YES;
    }
    [self alignLights];
    if (active && ![key isEqual:self.active]) {
        self.active=key;
        for (FPCell *cell in self.cells) {
            cell.selectedTab=cell==c;
            cell.closeButton.hidden=!(cell.selectedTab || cell.hovering);
            cell.needsDisplay=YES;
        }
        self.reveal=YES; self.needsLayout=YES;
    }
    c.closeButton.hidden=!(c.selectedTab || c.hovering);
    if ([title isEqual:c.name] && [symbol isEqual:c.symbol] && (!ram || [ram isEqual:c.ram])) return;
    c.name=title; c.symbol=symbol;
    if (ram) c.ram=ram;
    c.toolTip=[NSString stringWithFormat:@"%@  ·  %@",c.name,c.ram];
    c.accessibilityLabel=c.toolTip;
    c.needsDisplay=YES;
}
- (void)remove:(NSString *)key {
    FPCell *c=[self lookup:key];
    if (!c) return;
    [c removeFromSuperview]; [self.cells removeObject:c];
    self.needsLayout=YES; self.reveal=YES;
}
- (void)layout {
    [super layout];
    [self alignLights];
    CGFloat width=NSWidth(self.bounds);
    CGFloat available=MAX(1,width-120-40-38-24);
    CGFloat tabWidth=MAX(152,MIN(220,floor(available/MAX(1,self.cells.count))));
    CGFloat total=tabWidth*self.cells.count;
    self.home.frame=NSMakeRect(80,0,40,38);
    self.scroll.frame=NSMakeRect(120,0,MIN(available,total),38);
    [self.scroll.documentView setFrame:NSMakeRect(0,0,total,38)];
    self.plus.frame=NSMakeRect(NSMaxX(self.scroll.frame)+7,7,24,24);
    self.options.frame=NSMakeRect(width-40,0,40,38);
    CGFloat x=0;
    for (FPCell *c in self.cells) {
        c.frame=NSMakeRect(x,0,tabWidth,38);
        c.closeButton.frame=NSMakeRect(tabWidth-24,9,20,20);
        x+=tabWidth;
    }
    if (self.reveal) {[[self lookup:self.active] scrollRectToVisible:[self lookup:self.active].bounds];self.reveal=NO;}
}
- (BOOL)checkCount:(NSUInteger)count measured:(NSUInteger)measured {
    [self layoutSubtreeIfNeeded];
    NSUInteger readings=0;
    for (FPCell *c in self.cells) if ([c.ram hasSuffix:@" MiB"]) readings++;
    NSView *root=self.window.contentView;
    while (root.superview) root=root.superview;
    NSButton *traffic=[self.window standardWindowButton:NSWindowCloseButton];
    NSRect light=[self convertRect:traffic.bounds fromView:traffic];
    NSView *hit=[root hitTest:[self convertPoint:NSMakePoint(155,19) toView:root]];
    NSView *plus=[root hitTest:[self.plus convertPoint:NSMakePoint(12,12) toView:root]];
    NSView *trafficHit=[root hitTest:[traffic convertPoint:NSMakePoint(7,8) toView:root]];
    NSView *editor=[root hitTest:[self convertPoint:NSMakePoint(260,-10) toView:root]];
    NSLog(@"Content hit below strip=%@",editor.class);
    NSLog(@"Strip count=%lu RAM=%lu frame=%@ tab=%@ plus=%@",(unsigned long)self.cells.count,
          (unsigned long)readings,NSStringFromRect(self.frame),hit.class,plus.class);
    FPCell *current=[self lookup:self.active];
    NSButton *close=current.closeButton;
    NSView *closeHit=[root hitTest:[close convertPoint:NSMakePoint(10,10) toView:root]];
    NSLog(@"Traffic %@, close=%@, document=%@, first=%@",NSStringFromRect(light),closeHit.class,NSStringFromRect([self.scroll.documentView frame]),NSStringFromRect(self.cells.firstObject.frame));
    return fabs(NSMidY(light)-19)<=1 && trafficHit==traffic && closeHit==close && self.cells.count==count && readings>=measured && [hit isKindOfClass:FPCell.class] && plus==self.plus;
}
@end
