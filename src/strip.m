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
static NSString *localized(NSString *en,NSString *ko) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"] ? ko : en;
}

@interface FPStrip (HomeMenu)
- (NSMenu *)homeMenu;
@end
@implementation FPStripButton
- (void)mouseDown:(NSEvent *)event { [self.strip clearSelection]; [super mouseDown:event]; }
- (void)rightMouseDown:(NSEvent *)event { [self.strip clearSelection]; [super rightMouseDown:event]; }
- (void)otherMouseDown:(NSEvent *)event { [self.strip clearSelection]; [super otherMouseDown:event]; }
@end
@interface FPControl : FPStripButton
@property(strong) NSTrackingArea *area;
@property BOOL over;
@end
@implementation FPControl
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (NSMenu *)menuForEvent:(NSEvent *)event {
    if ([self.identifier isEqual:@"home"]) return [(FPStrip *)self.target homeMenu];
    return [super menuForEvent:event];
}
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (_area) [self removeTrackingArea:_area];
    _area=[[NSTrackingArea alloc] initWithRect:NSZeroRect options:NSTrackingActiveInKeyWindow |
        NSTrackingInVisibleRect | NSTrackingMouseEnteredAndExited owner:self userInfo:nil];
    [self addTrackingArea:_area];
}
- (void)mouseEntered:(NSEvent *)e {self.over=YES; self.needsDisplay=YES;}
- (void)mouseExited:(NSEvent *)e {self.over=NO; self.needsDisplay=YES;}
- (void)drawRect:(NSRect)rect {
    if (self.over || self.highlighted) {
        [(self.highlighted ? gray(210,76) : gray(224,58)) setFill];
        [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:5 yRadius:5] fill];
    }
    [super drawRect:rect];
}
@end
static NSButton *control(NSString *symbol,NSString *hint,id target,SEL selector) {
    FPControl *b=[FPControl buttonWithTitle:@"" target:target action:selector];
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
- (NSMenu *)menuForTab:(FPCell *)tab;
@end

@interface FPCell : NSButton
@property(copy) NSString *key;
@property(copy) NSString *name;
@property(copy) NSString *symbol;
@property(copy) NSString *ram;
@property(strong) FPGroupHeader *group;
@property BOOL selectedTab;
@property(nonatomic) BOOL hovering;
@property(strong) NSButton *closeButton;
@property(strong) NSTrackingArea *tracking;
@end
@implementation FPCell
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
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
- (void)setHovering:(BOOL)value {
    _hovering=value; self.group.needsDisplay=YES;
}
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (NSMenu *)menuForEvent:(NSEvent *)event {
    FPStrip *strip=self.target;
    if (strip.invoke) strip.invoke([@"group/context/" stringByAppendingString:self.key]);
    return [(FPStrip *)self.target menuForTab:self];
}
- (void)rightMouseDown:(NSEvent *)event {
    [NSMenu popUpContextMenu:[self menuForEvent:event] withEvent:event forView:self];
}
- (void)mouseDown:(NSEvent *)event {
    if (event.modifierFlags & NSEventModifierFlagControl) {
        [self rightMouseDown:event];
        return;
    }
    [(FPStrip *)self.target dragCell:self event:event];
}
- (void)drawRect:(NSRect)dirty {
    CGFloat width=NSWidth(self.bounds);
    if (self.group) {
        NSBezierPath *chip=[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(2,7,width-4,24) xRadius:5 yRadius:5];
        if (self.selectedTab || self.hovering) {
            [(self.selectedTab ? gray(255,44) : [NSColor.labelColor colorWithAlphaComponent:.08]) setFill];
            [chip fill];
            [[NSColor.labelColor colorWithAlphaComponent:.14] setStroke]; [chip stroke];
        }
    } else {
    fill(self.bounds,self.selectedTab ? gray(255,44) : self.hovering ? gray(230,55) : gray(240,30));
    separator(width-1);
    if (!self.selectedTab) fill(NSMakeRect(0,37,width,1),gray(219,64));
    }
    NSMutableParagraphStyle *style=[NSMutableParagraphStyle new];
    style.lineBreakMode=NSLineBreakByTruncatingTail;
    NSColor *ink=self.selectedTab || self.hovering ? NSColor.labelColor : NSColor.secondaryLabelColor;
    NSDictionary *font=@{NSFontAttributeName:[NSFont systemFontOfSize:11 weight:NSFontWeightMedium],
                         NSForegroundColorAttributeName:ink, NSParagraphStyleAttributeName:style};
    NSDictionary *small=@{NSFontAttributeName:[NSFont monospacedDigitSystemFontOfSize:10 weight:NSFontWeightRegular],
                           NSForegroundColorAttributeName:NSColor.secondaryLabelColor};
    NSDictionary *colors=@{@"◆":NSColor.systemBlueColor,@"✳":NSColor.systemPurpleColor,@"▤":NSColor.systemOrangeColor};
    NSString *icon=self.symbol.length ? self.symbol : @"▱";
    [icon drawAtPoint:NSMakePoint(8,10) withAttributes:@{NSFontAttributeName:[NSFont systemFontOfSize:14],
        NSForegroundColorAttributeName:colors[icon] ?: ink}];
    CGFloat right=width-27, rw=ceil([self.ram sizeWithAttributes:small].width);
    [self.ram drawAtPoint:NSMakePoint(right-rw,13) withAttributes:small];
    NSString *display=self.name;
    for (NSString *suffix in @[@" – Figma",@" - Figma",@" | Figma"]) {
        if ([display hasSuffix:suffix]) display=[display substringToIndex:display.length-suffix.length];
    }
    [display drawInRect:NSMakeRect(32,12,MAX(1,right-rw-40),15) withAttributes:font];
}
@end

@interface FPTabScroller : NSScrollView
@end
@implementation FPTabScroller
- (NSView *)hitTest:(NSPoint)point {
    if (!self.hidden && NSPointInRect(point,self.frame)) {
        NSPoint local=[self.documentView convertPoint:point fromView:self.superview];
        for (FPCell *cell in self.documentView.subviews) {
            if ([(NSView *)cell isKindOfClass:FPGroupHeader.class]) {
                FPGroupHeader *h=(FPGroupHeader *)(NSView *)cell;
                if (NSPointInRect(local,NSMakeRect(NSMinX(h.frame),0,h.labelWidth,38))) return h;
                continue;
            }
            if (![cell isKindOfClass:FPCell.class] || cell.hidden || !NSPointInRect(local,cell.frame)) continue;
            NSPoint inner=[cell convertPoint:local fromView:self.documentView];
            if (!cell.closeButton.hidden && NSPointInRect(inner,cell.closeButton.frame))
                return cell.closeButton;
            return cell;
        }
    }
    return [super hitTest:point];
}
@end

// Raise the dragged view without detaching it from the scroll view.
static NSComparisonResult dragOrder(NSView *a, NSView *b, void *context) {
    NSView *dragged=(__bridge NSView *)context;
    if ([dragged isKindOfClass:FPGroupHeader.class]) {
        // On release put every group background back below the cells.
        BOOL moving=((FPGroupHeader *)dragged).dragging;
        NSInteger (^rank)(NSView *)=^NSInteger(NSView *v) {
            if ([v isKindOfClass:FPGroupHeader.class]) return moving && v==dragged ? 2 : 0;
            return moving && [v isKindOfClass:FPCell.class] && ((FPCell *)v).group==dragged ? 3 : 1;
        };
        return (NSComparisonResult)(rank(a)-rank(b)>0 ? 1 : rank(a)<rank(b) ? -1 : 0);
    }
    if (a==dragged) return NSOrderedDescending;
    if (b==dragged) return NSOrderedAscending;
    return NSOrderedSame;
}

@interface FPStrip ()
@property(strong) NSButton *home,*plus,*options;
@property(strong) NSScrollView *scroll;
@property(strong) NSMutableArray<FPCell *> *cells;
@property(copy) NSString *active;
@property(copy) NSString *homeRAM,*homeKey;
@property(strong) NSMutableDictionary<NSString *,FPGroupHeader *> *headers;
@property BOOL reveal;
@property CGFloat dragTabWidth;
@property(weak) FPGroupHeader *pendingEditor;
@end
@implementation FPStrip
- (instancetype)initWithFrame:(NSRect)frame {
    if (!(self=[super initWithFrame:frame])) return nil;
    _headers=[NSMutableDictionary new];
    _cells=[NSMutableArray new];
    _home=control(@"house",localized(@"Home   ⌘O",@"홈   ⌘O"),self,@selector(run:));
    _home.identifier=@"home";
    _plus=control(@"plus",localized(@"New file   ⌘T",@"새 파일   ⌘T"),self,@selector(run:));
    _plus.identifier=@"new-tab";
    _options=control(@"chevron.down",@"Tab options",self,@selector(optionsMenu:));
    // Tab close buttons leave selection to the cell's context menu handler.
    for (FPStripButton *button in @[_home,_plus,_options]) button.strip=self;
    fp_register_strip(self);
    _scroll=[FPTabScroller new];
    // The strip occupies the title bar itself. AppKit's automatic top inset
    // otherwise gives drag autoscroll room to push the tabs out of view.
    _scroll.automaticallyAdjustsContentInsets=NO;
    _scroll.contentInsets=NSEdgeInsetsZero;
    _scroll.verticalScrollElasticity=NSScrollElasticityNone;
    _scroll.drawsBackground=NO;
    _scroll.documentView=[NSView new];
    _scroll.horizontalScrollElasticity=NSScrollElasticityNone;
    for (NSView *v in @[_home,_scroll,_plus,_options]) [self addSubview:v];
    return self;
}
- (void)drawRect:(NSRect)dirty {
    fill(self.bounds,gray(240,30));
    fill(NSMakeRect(0,0,NSWidth(self.bounds),1),gray(219,64));
    if ([self.active hasPrefix:@"home-"]) fill(self.home.frame,gray(255,44));
    separator(79); separator(119); separator(NSWidth(self.bounds)-40);
}
- (void)mouseDown:(NSEvent *)event {
    [self clearSelection];
    if (event.clickCount==2) [self.window performZoom:nil];
    else [self.window performWindowDragWithEvent:event];
}
- (void)clearSelection { if (self.invoke) self.invoke(@"group/clear/"); }
- (void)rightMouseDown:(NSEvent *)event { [self clearSelection]; [super rightMouseDown:event]; }
- (void)otherMouseDown:(NSEvent *)event { [self clearSelection]; [super otherMouseDown:event]; }
- (BOOL)hoveringGroup:(FPGroupHeader *)header {
    for (FPCell *cell in self.cells)
        if (cell.group==header && cell.hovering && !cell.hidden) return YES;
    return NO;
}
- (FPStrip *)otherStrip:(NSWindow *)window {
    if (!window || window==self.window || !window.visible) return nil;
    for (NSView *view in window.contentView.subviews) {
        if ([view isKindOfClass:FPStrip.class] && ((FPStrip *)view).active) return (FPStrip *)view;
    }
    return nil;
}
- (void)dragHeader:(FPGroupHeader *)h event:(NSEvent *)event grab:(CGFloat)grab finish:(BOOL)finish {
    if (!self.invoke || self.headers[h.groupID]!=h) return;
    NSView *doc=self.scroll.documentView;
    NSPoint point=event.locationInWindow;
    BOOL outside=!NSPointInRect([self convertPoint:point fromView:nil],NSInsetRect(self.bounds,-40,-40));
    if (!outside && !finish) [doc autoscroll:event];
    // Recompute from the committed order, never from the previous preview.
    self.needsLayout=YES;
    [self layoutSubtreeIfNeeded];
    CGFloat origin=NSMinX(h.frame), width=NSWidth(h.frame);
    CGFloat left=[doc convertPoint:point fromView:nil].x-grab;
    CGFloat dx=left-origin, probe=dx>0 ? left+width-25 : left+25;
    CGFloat slot=origin;
    NSString *before=h.firstKey;
    if (fabs(dx)>=12.5) {
        for (FPCell *c in self.cells) {
            if (c.group && ![c.group.firstKey isEqual:c.key]) continue;
            NSRect block=c.group ? c.group.frame : c.frame;
            if (NSMinX(block)==origin || [c.name hasPrefix:@"★ "]) continue;
            if (dx<0 && NSMinX(block)<origin && probe<=NSMidX(block)) {
                slot=NSMinX(block); before=c.key; break;
            }
            if (dx>0 && NSMinX(block)>origin) {
                if (probe<NSMidX(block)) break;
                slot=NSMaxX(block); before=@"";
            }
        }
        if (dx>0 && slot>origin) for (FPCell *c in self.cells) {
            if (c.group && ![c.group.firstKey isEqual:c.key]) continue;
            if (NSMinX(c.group ? c.group.frame : c.frame)>=slot) {before=c.key; break;}
        }
    }
    h.needsDisplay=YES;
    doc.needsDisplay=YES;
    [doc sortSubviewsUsingFunction:dragOrder context:(__bridge void *)h];
    if (finish) {
        NSPoint screen=[self.window convertPointToScreen:point];
        NSInteger number=[NSWindow windowNumberAtPoint:screen belowWindowWithWindowNumber:0];
        FPStrip *other=[self otherStrip:[NSApp windowWithWindowNumber:number]];
        BOOL join=other && NSPointInRect(screen,[other.window convertRectToScreen:
            [other convertRect:NSInsetRect(other.bounds,0,-12) toView:nil]]);
        if (join || outside) self.invoke([NSString stringWithFormat:@"group/transfer/%@/%@",h.groupID,join ? other.active : @""]);
        else self.invoke([NSString stringWithFormat:@"group/move/%@/%@",h.groupID,before]);
        return;
    }
    CGFloat boundary=0;
    for (FPCell *c in self.cells) {
        if (![c.name hasPrefix:@"★ "]) break;
        boundary=NSMaxX(c.frame);
    }
    CGFloat offset=MAX(boundary,MIN(NSWidth(doc.bounds)-width,left))-origin;
    for (NSView *v in doc.subviews) {
        if (v.hidden) continue;
        CGFloat x=NSMinX(v.frame);
        if (v==h || ([v isKindOfClass:FPCell.class] && ((FPCell *)v).group==h)) x+=offset;
        else if (x>=slot && x<origin) x+=width;
        else if (x>origin && x<slot) x-=width;
        [v setFrameOrigin:NSMakePoint(x,0)];
    }
}
- (void)moveUngrouped:(FPCell *)cell left:(CGFloat)left width:(CGFloat)width {
    NSUInteger index=MIN(self.cells.count-1,(NSUInteger)floor(left/width+0.5));
    NSUInteger from=[self.cells indexOfObjectIdenticalTo:cell];
    if (from!=index) {
        [self.cells removeObjectAtIndex:from];
        [self.cells insertObject:cell atIndex:index];
        self.invoke([NSString stringWithFormat:@"move/%@/%lu",cell.key,(unsigned long)index]);
        self.needsLayout=YES;
        [self layoutSubtreeIfNeeded];
    }
}
- (void)dragCell:(FPCell *)cell event:(NSEvent *)down {
    if (!self.invoke) return;
    self.invoke((down.modifierFlags & NSEventModifierFlagShift) ?
        [@"group/shift/" stringByAppendingString:cell.key] : @"group/clear/");
    self.invoke(cell.identifier);
    if (self.headers.count) [self layoutSubtreeIfNeeded];
    // Capture widths before the preview changes the strip order or removes a header.
    BOOL grouped=self.headers.count>0;
    CGFloat initialWidth=NSWidth(cell.frame);
    if (grouped) self.dragTabWidth=initialWidth;
    CGFloat initialLeft=NSMinX(cell.frame);
    CGFloat limit=NSWidth([self.scroll.documentView bounds])-initialWidth;
    NSMutableString *geometry=[NSMutableString stringWithFormat:@",%.8f",initialWidth];
    if (grouped) for (FPCell *tab in self.cells) {
        if ([tab.group.firstKey isEqual:tab.key]) [geometry appendFormat:@",%.8f",tab.group.labelWidth];
    }
    NSPoint start=down.locationInWindow;
    BOOL outside=NO, dragging=NO;
    CGFloat grab=[cell convertPoint:start fromView:nil].x;
    while (self.window) {
        NSEvent *e=[self.window nextEventMatchingMask:NSEventMaskLeftMouseDragged|NSEventMaskLeftMouseUp];
        if (!e || ![self.cells containsObject:cell]) break;
        NSPoint local=[self convertPoint:e.locationInWindow fromView:nil];
        outside=self.cells.count>1 && !NSPointInRect(local,NSInsetRect(self.bounds,-20,-20));
        cell.alphaValue=outside ? 0.48 : 1;
        NSView *doc=self.scroll.documentView;
        CGFloat rawLeft=[doc convertPoint:e.locationInWindow fromView:nil].x-grab;
        if (e.type==NSEventTypeLeftMouseUp) {
            NSPoint screen=[self.window convertPointToScreen:e.locationInWindow];
            NSInteger number=[NSWindow windowNumberAtPoint:screen belowWindowWithWindowNumber:0];
            FPStrip *other=[self otherStrip:[NSApp windowWithWindowNumber:number]];
            BOOL join=other && NSPointInRect(screen,[other.window convertRectToScreen:[other convertRect:other.bounds toView:nil]]);
            if (dragging && grouped) {
                if (join || outside) self.invoke([@"group/preview/" stringByAppendingString:cell.key]);
                else self.invoke([NSString stringWithFormat:@"group/drop/%@/%.8f%@",cell.key,rawLeft,geometry]);
            }
            if (join) self.invoke([NSString stringWithFormat:@"join/%@/%@",cell.key,other.active]);
            else if (outside) self.invoke([@"detach/" stringByAppendingString:cell.key]);
            break;
        }
        if (outside || (grouped ? (!dragging && fabs(rawLeft-initialLeft)<12.5) :
                                  fabs(e.locationInWindow.x-start.x)<4)) continue;
        if (!dragging) {
            dragging=YES;
            if (doc.subviews.lastObject!=cell)
                [doc sortSubviewsUsingFunction:dragOrder context:(__bridge void *)cell];
        }
        [doc autoscroll:e];
        CGFloat width=MAX(1,NSWidth(cell.frame));
        CGFloat left=MIN(NSWidth(doc.bounds)-width,MAX(0,[doc convertPoint:e.locationInWindow fromView:nil].x-grab));
        if (grouped) {
            rawLeft=[doc convertPoint:e.locationInWindow fromView:nil].x-grab;
            self.invoke([NSString stringWithFormat:@"group/preview/%@/%.8f%@",cell.key,rawLeft,geometry]);
            [self layoutSubtreeIfNeeded];
            left=MAX(0,MIN(limit,rawLeft));
        } else {
            [self moveUngrouped:cell left:left width:width];
        }
        [cell setFrameOrigin:NSMakePoint(left,0)];
    }
    self.dragTabWidth=0;
    cell.alphaValue=1;
    if (dragging) {
        // Frame moves can leave cached pixels under overlapping tabs. RAM
        // refreshes skip unchanged cells, so explicitly repaint on drop.
        self.scroll.documentView.needsDisplay=YES;
        for (FPCell *tab in self.cells) tab.needsDisplay=YES;
    }
    self.needsLayout=YES;
    [self layoutSubtreeIfNeeded];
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
- (void)run:(NSButton *)button {
    if (!self.invoke) return;
    self.invoke(button.identifier);
}
- (void)menuAction:(NSMenuItem *)item {if (self.invoke) self.invoke(item.representedObject);}
- (void)add:(NSMenu *)menu text:(NSString *)title command:(NSString *)command {
    NSMenuItem *item=[menu addItemWithTitle:title action:@selector(menuAction:) keyEquivalent:@""];
    item.target=self; item.representedObject=command;
}
// Bit values mirror desktop::menu_flags, queried at menu-open time.
enum { FPShare=1, FPLive=2 };
enum { FPFigma=4 };
- (void)addCopy:(NSMenu *)menu command:(NSString *)command {
    [self add:menu text:localized(@"Copy Link",@"링크 복사") command:command];
    menu.itemArray.lastObject.keyEquivalent=@"l";
    menu.itemArray.lastObject.keyEquivalentModifierMask=NSEventModifierFlagCommand;
}
- (NSMenu *)homeMenu {
    NSMenu *menu=[NSMenu new];
    int flags=!self.homeKey ? FPShare|FPLive : self.flags ? self.flags(self.homeKey.UTF8String) : 0;
    if (flags & FPShare) {
        [self addCopy:menu command:@"copy-home"];
        [menu addItem:NSMenuItem.separatorItem];
    }
    if (flags & FPLive) {
        [self add:menu text:localized(@"Reload",@"다시 로드")
            command:self.homeKey ? [@"reload/" stringByAppendingString:self.homeKey] : @"reload-home"];
        [menu addItem:NSMenuItem.separatorItem];
    }
    [self add:menu text:localized(@"Close Other Tabs",@"다른 탭 닫기") command:@"close-all"];
    return menu;
}
- (NSMenu *)menuForTab:(FPCell *)tab {
    NSMenu *menu=[NSMenu new];
    BOOL pinned=[tab.name hasPrefix:@"★ "];
    [self add:menu text:pinned ? localized(@"Unpin Tab",@"탭 고정 해제") : localized(@"Pin Tab",@"탭 고정")
        command:[@"pin/" stringByAppendingString:tab.key]];
    if (self.cells.count>1)
        [self add:menu text:localized(@"Move Tab to New Window",@"새 창으로 탭 이동")
            command:[@"detach/" stringByAppendingString:tab.key]];
    for (NSWindow *window in NSApp.windows) {
        FPStrip *other=[self otherStrip:window];
        if (!other) continue;
        NSString *title=[NSString stringWithFormat:@"%@  ›  %@",localized(@"Move Tab to Window",@"다음 창으로 탭 이동"),window.title];
        [self add:menu text:title command:[NSString stringWithFormat:@"join/%@/%@",tab.key,other.active]];
    }
    [menu addItem:NSMenuItem.separatorItem];
    BOOL sleeping=[tab.ram isEqual:@"◌"];
    NSString *sleepAction=sleeping ? localized(@"Wake Tab",@"탭 깨우기") :
        [tab.symbol isEqual:@"◷"] ? localized(@"Cancel Sleep Timer",@"절전 예약 취소") :
        localized(@"Deep Sleep…",@"깊은 절전…");
    if (![tab.ram isEqual:@"⚠"]) [self add:menu text:sleepAction command:[@"sleep/" stringByAppendingString:tab.key]];
    [self add:menu text:localized(@"Reopen Closed Tab",@"닫은 탭 다시 열기") command:@"reopen"];
    [self add:menu text:localized(@"Close Tab",@"탭 닫기") command:tab.closeButton.identifier];

    [menu addItem:NSMenuItem.separatorItem];
    int flags=self.flags ? self.flags(tab.key.UTF8String) : 0;
    if (flags & FPShare) [self addCopy:menu command:[@"copy/" stringByAppendingString:tab.key]];
    if (flags & FPLive) [self add:menu text:localized(@"Reload",@"다시 로드")
        command:[@"reload/" stringByAppendingString:tab.key]];
    if (!pinned) {
        if (!menu.itemArray.lastObject.separatorItem) [menu addItem:NSMenuItem.separatorItem];
        if (tab.group) [self add:menu text:localized(@"Remove from Tab Group",@"탭 그룹에서 제거")
            command:[@"group/remove/" stringByAppendingString:tab.key]];
        NSMenuItem *add=[menu addItemWithTitle:localized(@"Add to Tab Group",@"탭 그룹에 추가") action:nil keyEquivalent:@""];
        add.representedObject=@"add-group";
        NSMenu *sub=[NSMenu new]; add.submenu=sub;
        [self add:sub text:localized(@"New Tab Group",@"새 탭 그룹") command:[@"group/new/" stringByAppendingString:tab.key]];
        for (FPCell *other in self.cells) {
            FPGroupHeader *h=other.group;
            if (h==tab.group || ![other.key isEqual:h.firstKey]) continue;
            if (sub.numberOfItems==1) [sub addItem:NSMenuItem.separatorItem];
            [self add:sub text:h.name command:[NSString stringWithFormat:@"group/add/%@/%@",tab.key,h.groupID]];
        }
    }
    if (flags & FPShare) [self add:menu text:localized(@"Open in Browser",@"브라우저에서 열기")
        command:[@"browser/" stringByAppendingString:tab.key]];
    if (flags & FPFigma) [self add:menu text:localized(@"Open in Figma App",@"Figma 앱에서 열기")
        command:[@"figma/" stringByAppendingString:tab.key]];
    if (!pinned || (flags & (FPShare|FPLive))) [menu addItem:NSMenuItem.separatorItem];
    [self add:menu text:localized(@"Close Other Tabs",@"다른 탭 닫기") command:[@"others/" stringByAppendingString:tab.key]];
    [self add:menu text:localized(@"Close All Tabs",@"모든 탭 닫기") command:@"close-all"];
    return menu;
}
- (NSArray *)commands:(NSMenu *)menu {
    NSMutableArray *commands=[NSMutableArray new];
    for (NSMenuItem *item in menu.itemArray) {
        NSString *op=[item.representedObject componentsSeparatedByString:@"/"].firstObject;
        [commands addObject:item.separatorItem ? @"-" : op ?: @""];
    }
    return commands;
}
- (void)openPendingEditor:(FPGroupHeader *)header {
    if (header!=self.pendingEditor) return;
    self.pendingEditor=nil;
    if (self.headers[header.groupID]!=header) return;
    [self layoutSubtreeIfNeeded];
    [header scrollRectToVisible:NSMakeRect(0,0,header.labelWidth,38)];
    [header editGroup];
}
// Exercise preview layout in isolation without changing the live model.
- (int)checkDragLayout {
    FPCell *pin=[self lookup:@"pin"], *tab=[self lookup:@"tab"];
    NSView *doc=self.scroll.documentView;
    for (NSNumber *width in @[@500,@800,@1100]) {
        [self setFrameSize:NSMakeSize(width.doubleValue,38)];
        [self applyGroups:@"pin\ntab g 0 1 Long group name for the width test" edit:@""];
        [self layoutSubtreeIfNeeded];
        [tab scrollRectToVisible:tab.bounds];
        CGFloat initial=NSWidth(tab.frame);
        NSRect viewport=self.scroll.frame, document=doc.frame;
        NSPoint point=[doc convertPoint:NSMakePoint(NSMinX(tab.frame)+13,0) toView:self];
        self.dragTabWidth=initial;
        [self applyGroups:@"pin\ntab" edit:@""];
        [self layoutSubtreeIfNeeded];
        if (self.headers.count || !NSEqualRects(viewport,self.scroll.frame) ||
            !NSEqualRects(document,doc.frame) || NSWidth(tab.frame)!=initial ||
            [doc convertPoint:point fromView:self].x!=NSWidth(document)-12-initial+13) return 12;
        self.dragTabWidth=0;
        self.needsLayout=YES;
        [self layoutSubtreeIfNeeded];
        if (NSWidth(doc.frame)==NSWidth(document) && NSWidth(tab.frame)==initial) return 13;
    }
    CGFloat width=NSWidth(tab.frame);
    __block NSString *move=nil;
    self.invoke=^(NSString *command) { move=command; };
    [self moveUngrouped:tab left:0 width:width];
    if (self.cells.firstObject!=tab || ![move isEqual:@"move/tab/0"]) return 14;
    [self moveUngrouped:pin left:0 width:width];
    if (self.cells.firstObject!=pin || ![move isEqual:@"move/pin/0"]) return 15;
    return 0;
}
- (int)checkGroup:(const char **)lastClose {
    FPGroupHeader *header=self.headers.allValues.firstObject;
    if (!header) return 2;
    FPCell *cell=[self lookup:header.firstKey];
    if (!cell) return 3;
    if (cell.selectedTab) return 4;
    if (![header acceptsFirstMouse:nil]) return 5;
    // Smoke checks the group before the queued menu action can run.
    if (self.pendingEditor) [self openPendingEditor:header];
    FPCell *previous=[self lookup:self.active];
    NSString *key=self.active;
    int failure=[header checkEditorWithSelection:^{
        [self update:cell.key title:cell.name icon:cell.symbol ram:cell.ram active:YES];
        [self update:key title:previous.name icon:previous.symbol ram:previous.ram active:YES];
    }];
    *lastClose=header.lastCloseReason ?: "none";
    if (failure) return failure;
    [self layoutSubtreeIfNeeded];
    cell.hovering=YES;
    for (NSInteger clicks=1;clicks<=2;clicks++) {
        NSEvent *event=[NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSZeroPoint
            modifierFlags:0 timestamp:0 windowNumber:self.window.windowNumber context:nil
            eventNumber:clicks clickCount:clicks pressure:1];
        [header mouseDown:event];
        [header mouseUp:event];
        if (clicks==1) {
            if (self.reveal) return 6;
            if (header.expanded) return 7;
            if (!cell.hidden) return 8;
            if (cell.hovering) return 9;
        }
    }
    if (!header.expanded) return 10;
    if (cell.hidden) return 11;
    FPStrip *fixture=[[FPStrip alloc] initWithFrame:self.bounds];
    [fixture update:@"pin" title:@"★ Pin" icon:@"" ram:nil active:NO];
    [fixture update:@"tab" title:@"Tab" icon:@"" ram:nil active:NO];
    return [fixture checkDragLayout];
}
- (BOOL)checkMenus {
    FPCell *tab=[self lookup:self.active];
    if (!tab) return NO;
    NSMenu *menu=[self menuForTab:tab];
    NSMenu *home=[self homeMenu];
    NSMutableArray *expected=[@[@"pin",@"detach"] mutableCopy];
    for (NSWindow *window in NSApp.windows) {
        if ([self otherStrip:window]) [expected addObject:@"join"];
    }
    if (![expected containsObject:@"join"]) return NO;
    [expected addObjectsFromArray:@[@"-",@"sleep",@"reopen",@"close",@"-",@"copy",@"reload",
        @"-",@"add-group",@"browser",@"-",@"others",@"close-all"]];
    if (self.flags && (self.flags(tab.key.UTF8String) & FPFigma))
        [expected insertObject:@"figma" atIndex:[expected indexOfObject:@"browser"]+1];
    NSMenu *sub=[menu itemAtIndex:[expected indexOfObject:@"add-group"]].submenu;
    if (sub.numberOfItems!=1 || ![sub.itemArray.firstObject.representedObject hasPrefix:@"group/new/"]) return NO;
    return [[self commands:menu] isEqual:expected] &&
        [[self commands:home] isEqual:@[@"copy-home",@"-",@"reload",@"-",@"close-all"]] &&
        [[menu itemAtIndex:[expected indexOfObject:@"copy"]].keyEquivalent isEqual:@"l"] &&
        [[home itemAtIndex:0].keyEquivalent isEqual:@"l"];
}
- (void)optionsMenu:(NSButton *)button {
    NSMenu *menu=[NSMenu new];
    [self add:menu text:localized(@"Tab Overview…",@"탭 한눈에 보기…") command:@"overview"];
    [self add:menu text:@"Find Tab…    ⌘⇧A" command:@"find"];
    for (FPCell *cell in self.cells) {
        [self add:menu text:cell.name command:cell.identifier];
        menu.itemArray.lastObject.state=cell.selectedTab ? NSControlStateValueOn : NSControlStateValueOff;
    }
    [menu addItem:NSMenuItem.separatorItem];
    [self add:menu text:@"Back" command:@"back"];
    [self add:menu text:@"Forward" command:@"forward"];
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
    BOOL home=[key hasPrefix:@"home-"];
    FPCell *c=[self lookup:key];
    if (home) {
        self.homeKey=key;
        if (ram) self.homeRAM=ram;
        if (@available(macOS 11,*)) {
            NSString *symbol=[self.homeRAM isEqual:@"⚠"] ? @"exclamationmark.triangle" : @"house";
            self.home.image=[NSImage imageWithSystemSymbolName:symbol accessibilityDescription:nil];
        }
        self.home.toolTip=[NSString stringWithFormat:@"%@   ⌘O  ·  %@",localized(@"Home",@"홈"),self.homeRAM ?: @"—"];
    } else if (!c) {
        c=[FPCell new]; c.key=key; c.ram=@"—"; c.bordered=NO;
        c.target=self; c.action=@selector(run:);
        c.identifier=[@"switch/" stringByAppendingString:key];
        c.closeButton=control(@"xmark",@"Close tab",self,@selector(run:));
        c.closeButton.identifier=[@"close/" stringByAppendingString:key];
        c.closeButton.controlSize=NSControlSizeSmall;
        [c addSubview:c.closeButton];
        [self.cells addObject:c];
        [self.scroll.documentView addSubview:c];
        self.needsLayout=YES;
    }
    [self alignLights];
    if (active && ![key isEqual:self.active]) {
        for (FPGroupHeader *header in self.headers.allValues) [header selectionChanged];
        self.active=key;
        self.needsDisplay=YES;
        self.home.contentTintColor=home ? NSColor.labelColor : NSColor.secondaryLabelColor;
        self.home.accessibilityValue=home ? @YES : @NO;
        for (FPCell *cell in self.cells) {
            cell.selectedTab=cell==c;
            cell.closeButton.hidden=!(cell.selectedTab || cell.hovering);
            cell.needsDisplay=YES;
        }
        self.reveal=YES; self.needsLayout=YES;
    }
    if (home) return;
    c.closeButton.hidden=!(c.selectedTab || c.hovering);
    if ([title isEqual:c.name] && [symbol isEqual:c.symbol] && (!ram || [ram isEqual:c.ram])) return;
    c.name=title; c.symbol=symbol;
    if (ram) c.ram=ram;
    NSString *usage=[c.ram isEqual:@"◌"] ? localized(@"Deep sleep · Select to reload",@"깊은 절전 · 선택하면 다시 열립니다") : c.ram;
    c.toolTip=[NSString stringWithFormat:@"%@  ·  %@",c.name,usage];
    c.accessibilityLabel=c.toolTip;
    c.needsDisplay=YES;
}
- (void)remove:(NSString *)key {
    FPCell *c=[self lookup:key];
    if (!c) return;
    if ([self.active isEqual:key]) {
        for (FPGroupHeader *header in self.headers.allValues) [header selectionChanged];
        self.active=nil;
    }
    c.hovering=NO;
    [c removeFromSuperview]; [self.cells removeObject:c];
    self.needsLayout=YES;
}
- (void)applyGroups:(NSString *)data edit:(NSString *)focus {
    NSMutableArray *order=[NSMutableArray new];
    NSMutableDictionary *next=[NSMutableDictionary new];
    for (NSString *line in [data componentsSeparatedByString:@"\n"]) {
        if (!line.length) continue;
        NSArray<NSString *> *parts=[line componentsSeparatedByString:@" "];
        FPCell *cell=[self lookup:parts.firstObject];
        if (!cell) continue;
        [order addObject:cell];
        FPGroupHeader *h=nil;
        if (parts.count>=5) {
            NSString *key=parts[1];
            h=next[key];
            if (!h) {
                h=self.headers[key] ?: [FPGroupHeader new];
                h.groupID=key; h.strip=self; h.firstKey=cell.key;
                h.color=parts[2].integerValue; h.expanded=parts[3].integerValue & 1; h.activeGroup=NO;
                h.name=[[parts subarrayWithRange:NSMakeRange(4,parts.count-4)] componentsJoinedByString:@" "];
                h.accessibilityLabel=h.name; h.accessibilityExpanded=h.expanded;
                h.accessibilityRole=NSAccessibilityButtonRole; h.accessibilityElement=YES;
                if (!h.superview) [self.scroll.documentView addSubview:h positioned:NSWindowBelow relativeTo:nil];
                h.needsDisplay=YES;
                next[key]=h;
            }
            if (cell.selectedTab || (parts[3].integerValue & 2)) h.activeGroup=YES;
        }
        if (cell.group!=h && cell.hovering) cell.group.needsDisplay=YES;
        cell.group=h;
        cell.hidden=h && !h.expanded;
        if (cell.hidden) {
            cell.hovering=NO;
            cell.closeButton.hidden=YES;
        }
        cell.needsDisplay=YES;
    }
    for (NSString *key in self.headers) if (!next[key]) [self.headers[key] removeFromSuperview];
    self.headers=next;
    if (order.count==self.cells.count) self.cells=order;
    self.needsLayout=YES;
    FPGroupHeader *header=next[focus];
    if (header) {
        self.pendingEditor=header;
        dispatch_async(dispatch_get_main_queue(), ^{ [self openPendingEditor:header]; });
    }
}
- (void)layout {
    [super layout];
    [self alignLights];
    CGFloat width=NSWidth(self.bounds);
    // Keep the clip origin and hit coordinates stable when a preview drops a header.
    CGFloat tabWidth=self.dragTabWidth;
    if (!tabWidth) {
        CGFloat available=MAX(1,width-120-40-38-24-(self.updateButton.hidden ? 0 : 86));
        CGFloat extra=0;
        NSUInteger visible=0;
        for (FPCell *cell in self.cells) if (!cell.hidden) visible++;
        for (FPGroupHeader *h in self.headers.allValues) extra+=h.labelWidth+(h.expanded ? 12 : 0);
        tabWidth=MAX(152,MIN(220,floor((available-extra)/MAX(1,visible))));
        CGFloat total=tabWidth*visible+extra;
        self.home.frame=NSMakeRect(80,0,40,38);
        self.scroll.frame=NSMakeRect(120,0,MIN(available,total),38);
        [self.scroll.documentView setFrame:NSMakeRect(0,0,total,38)];
    }
    self.plus.frame=NSMakeRect(NSMaxX(self.scroll.frame)+7,7,24,24);
    self.updateButton.frame=NSMakeRect(width-126,6,82,26);
    self.options.frame=NSMakeRect(width-40,0,40,38);
    CGFloat x=0;
    for (FPCell *c in self.cells) {
        FPGroupHeader *h=c.group;
        if ([h.firstKey isEqual:c.key]) {
            NSUInteger count=0;
            if (h.expanded) for (FPCell *member in self.cells) if (member.group==h) count++;
            h.frame=NSMakeRect(x,0,h.labelWidth+count*tabWidth+(h.expanded ? 12 : 0),38);
            x+=h.labelWidth;
        }
        if (c.hidden) continue;
        NSRect frame=NSMakeRect(x,0,tabWidth,38);
        if (!NSEqualRects(c.frame,frame)) {
            c.frame=frame;
            c.needsDisplay=YES;
        }
        c.closeButton.frame=NSMakeRect(tabWidth-24,9,20,20);
        x+=tabWidth;
        if (h && x==NSMaxX(h.frame)-12) x+=12;
    }
    if (self.reveal) {
        FPCell *current=[self lookup:self.active];
        if (current) [current scrollRectToVisible:current.bounds];
        self.reveal=NO;
    }
    for (FPGroupHeader *header in self.headers.allValues) [header checkEditorAnchor];
}
- (BOOL)checkCount:(NSUInteger)count measured:(NSUInteger)measured {
    [self layoutSubtreeIfNeeded];
    NSUInteger readings=[self.homeRAM hasSuffix:@" MiB"] ? 1 : 0;
    NSView *homeHit=[self hitTest:[self convertPoint:NSMakePoint(100,19) toView:self.superview]];
    if (homeHit!=self.home) return NO;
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
    if ([self.active hasPrefix:@"home-"]) {
        return self.cells.count+1==count && readings>=measured && plus==self.plus &&
               [self.home.accessibilityValue boolValue] && ![self.cells filteredArrayUsingPredicate:
                  [NSPredicate predicateWithFormat:@"selectedTab == YES"]].count;
    }
    FPCell *current=[self lookup:self.active];
    if ([self menuForTab:current].numberOfItems<5) return NO;
    NSButton *close=current.closeButton;
    NSView *closeHit=[root hitTest:[close convertPoint:NSMakePoint(10,10) toView:root]];
    NSLog(@"Traffic %@, close=%@, document=%@, first=%@",NSStringFromRect(light),closeHit.class,NSStringFromRect([self.scroll.documentView frame]),NSStringFromRect(self.cells.firstObject.frame));
    return fabs(NSMidY(light)-19)<=1 && trafficHit==traffic && closeHit==close && self.cells.count+(self.homeRAM!=nil)==count && readings>=measured && [hit isKindOfClass:FPCell.class] && plus==self.plus;
}
@end
