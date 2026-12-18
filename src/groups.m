#import "strip.h"

extern void fp_activate(void);

static NSString *label(NSString *en,NSString *ko) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"] ? ko : en;
}
NSArray<NSString *> *fpColorNames(void) {
    return @[label(@"Red",@"레드"),label(@"Persimmon",@"감색"),label(@"Yellow",@"노랑"),
        label(@"Green",@"그린"),label(@"Blue",@"블루"),label(@"Purple",@"보라색"),label(@"Pink",@"핑크"),label(@"Grey",@"회색")];
}
NSColor *fpPalette(NSInteger index,NSInteger shade) {
    static const unsigned colors[][3]={
        {0xf8e5e2,0x60332a,0xeba99d},{0xf8e9e2,0x603a2a,0xebb49d},
        {0xfdeece,0x5c4100,0xe8cd7d},{0xdaecdf,0x476656,0x9fc1aa},
        {0xe3ecf2,0x394360,0xafbccf},{0xede7f3,0x473956,0xc5b2dc},
        {0xf2e3ee,0x51344a,0xdaaace},{0xe6e6e6,0x444444,0xb3b3b3}
    };
    unsigned rgb=colors[index%8][shade];
    return [NSColor colorWithSRGBRed:(rgb>>16)/255. green:((rgb>>8)&255)/255. blue:(rgb&255)/255. alpha:1];
}
static NSDictionary *attributes(void) {
    return @{NSFontAttributeName:[NSFont systemFontOfSize:12 weight:NSFontWeightMedium],
             NSForegroundColorAttributeName:NSColor.labelColor};
}

@interface FPGroupPanel : NSPanel
@end
@implementation FPGroupPanel
- (BOOL)canBecomeKeyWindow { return YES; }
@end

@interface FPMenuButton : NSButton
@property BOOL hovering;
@end
@implementation FPMenuButton
- (instancetype)initWithFrame:(NSRect)frame {
    if (!(self=[super initWithFrame:frame])) return nil;
    self.bordered=NO;
    self.refusesFirstResponder=YES;
    self.font=[NSFont menuFontOfSize:0];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect
        options:NSTrackingActiveInKeyWindow|NSTrackingInVisibleRect|NSTrackingMouseEnteredAndExited
        owner:self userInfo:nil]];
    return self;
}
- (void)mouseEntered:(NSEvent *)event { self.hovering=YES; self.needsDisplay=YES; }
- (void)mouseExited:(NSEvent *)event { self.hovering=NO; self.needsDisplay=YES; }
- (void)drawRect:(NSRect)dirty {
    if (self.hovering) {
        [NSColor.selectedContentBackgroundColor setFill];
        [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:4 yRadius:4] fill];
    }
    [self.title drawAtPoint:NSMakePoint(8,4) withAttributes:@{
        NSFontAttributeName:self.font,
        NSForegroundColorAttributeName:self.hovering ? NSColor.selectedMenuItemTextColor : NSColor.labelColor}];
}
@end

@interface FPSwatch : FPMenuButton
@end
@implementation FPSwatch
- (void)drawRect:(NSRect)dirty {
    [fpPalette(self.tag,2) setFill];
    [[NSBezierPath bezierPathWithOvalInRect:NSInsetRect(self.bounds,2,2)] fill];
    if (self.hovering || self.state==NSControlStateValueOn) {
        [(self.state==NSControlStateValueOn ? NSColor.controlAccentColor : NSColor.labelColor) setStroke];
        [[NSBezierPath bezierPathWithOvalInRect:NSInsetRect(self.bounds,.5,.5)] stroke];
    }
}
@end

@interface FPGroupHeader () <NSWindowDelegate>
@property(strong) NSTextField *field;
@property(strong) FPGroupPanel *popup;
@property(strong) id outsideMonitor;
@property(copy) NSString *originalName;
@property NSPoint editorAnchor,start;
@property CGFloat grab;
@property BOOL trackingClick;
@end
@implementation FPGroupHeader
- (CGFloat)labelWidth { return MIN(200,ceil([self.name sizeWithAttributes:attributes()].width)+30); }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (NSView *)hitTest:(NSPoint)p {
    if (p.x>=NSMinX(self.frame)+self.labelWidth) return nil;
    return [super hitTest:p];
}
- (NSColor *)bandOverlay {
    if (self.activeGroup || self.popup || ![self.strip hoveringGroup:self]) return nil;
    return [NSColor.labelColor colorWithAlphaComponent:.08];
}
- (void)drawRect:(NSRect)dirty {
    BOOL dark=[[self.effectiveAppearance bestMatchFromAppearancesWithNames:
        @[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
    if (self.dragging) {
        [[NSColor colorWithWhite:(dark ? 56 : 245)/255. alpha:1] setFill];
        NSRectFill(self.bounds);
    }
    [fpPalette(self.color,dark) setFill];
    NSColor *border=[NSColor.labelColor colorWithAlphaComponent:.14];
    if (self.expanded) {
        NSRectFill(self.bounds);
        NSColor *overlay=self.bandOverlay;
        if (overlay) {
            [overlay setFill];
            NSRectFillUsingOperation(self.bounds,NSCompositingOperationSourceOver);
        }
        [border setFill];
        NSRectFillUsingOperation(NSMakeRect(0,0,NSWidth(self.bounds),1),NSCompositingOperationSourceOver);
        NSRectFillUsingOperation(NSMakeRect(NSWidth(self.bounds)-1,0,1,38),NSCompositingOperationSourceOver);
    } else {
        NSBezierPath *pill=[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(8,7,self.labelWidth-15,24) xRadius:5 yRadius:5];
        [pill fill]; [border setStroke]; [pill stroke];
    }
    [NSGraphicsContext saveGraphicsState];
    NSRectClip(NSMakeRect(0,0,185,38));
    CGContextRef ctx=NSGraphicsContext.currentContext.CGContext;
    CGContextBeginTransparencyLayer(ctx,NULL);
    [self.name drawAtPoint:NSMakePoint(15,12) withAttributes:attributes()];
    if (self.labelWidth>=200) {
        CGContextSetBlendMode(ctx,kCGBlendModeDestinationIn);
        NSGradient *fade=[[NSGradient alloc] initWithStartingColor:NSColor.blackColor endingColor:NSColor.clearColor];
        [fade drawFromPoint:NSMakePoint(177,0) toPoint:NSMakePoint(185,0) options:0];
    }
    CGContextEndTransparencyLayer(ctx);
    [NSGraphicsContext restoreGraphicsState];
}
- (void)send:(NSString *)op {
    if (self.strip.invoke) self.strip.invoke([NSString stringWithFormat:@"group/%@/%@",op,self.groupID]);
}
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (void)mouseDown:(NSEvent *)event {
    [self.strip clearSelection];
    if (event.modifierFlags & NSEventModifierFlagControl) [self editGroup];
    else {
        self.trackingClick=YES;
        self.start=event.locationInWindow;
        self.grab=[self convertPoint:self.start fromView:nil].x;
    }
}
- (void)mouseDragged:(NSEvent *)event {
    if (!self.trackingClick) return;
    NSPoint p=event.locationInWindow;
    NSPoint local=[self.strip convertPoint:p fromView:nil];
    if (!self.dragging && fabs(p.x-self.start.x)<=5 &&
        NSPointInRect(local,NSInsetRect(self.strip.bounds,-40,-40))) return;
    self.dragging=YES;
    [self.strip dragHeader:self event:event grab:self.grab finish:NO];
}
- (void)mouseUp:(NSEvent *)event {
    if (!self.trackingClick) return;
    self.trackingClick=NO;
    if (self.dragging) {
        self.dragging=NO;
        [self.strip dragHeader:self event:event grab:self.grab finish:YES];
    } else [self send:@"toggle"];
}
- (BOOL)accessibilityPerformShowMenu {
    [self editGroup];
    return self.popup!=nil;
}
- (void)rightMouseDown:(NSEvent *)event { [self.strip clearSelection]; [self editGroup]; }
- (void)commitName:(NSString *)name {
    if (![name isEqual:self.name] && self.strip.invoke)
        self.strip.invoke([NSString stringWithFormat:@"group/name/%@/%@",self.groupID,name]);
}
- (NSString *)editedName {
    NSText *editor=self.field.currentEditor;
    NSString *name=[(editor.string ?: self.field.stringValue) copy];
    if (![name stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet].length ||
        [name rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location!=NSNotFound) {
        self.field.stringValue=self.name;
        editor.string=self.name;
        return self.name;
    }
    return name;
}
- (void)finish:(const char *)reason cancel:(BOOL)cancel {
    FPGroupPanel *popup=self.popup;
    if (!popup) return;
    // Escape also undoes changes already committed on blur.
    NSString *name=cancel ? self.originalName : [self editedName];
    self.lastCloseReason=reason;
    self.popup=nil;
    self.originalName=nil;
    popup.delegate=nil;
    self.field.delegate=nil;
    NSNotificationCenter *center=NSNotificationCenter.defaultCenter;
    [center removeObserver:self name:NSWindowDidBecomeKeyNotification object:nil];
    [center removeObserver:self name:NSViewBoundsDidChangeNotification object:nil];
    [center removeObserver:self name:NSApplicationDidResignActiveNotification object:NSApp];
    [center removeObserver:self name:NSWindowWillCloseNotification object:popup.parentWindow];
    if (self.outsideMonitor) [NSEvent removeMonitor:self.outsideMonitor];
    self.outsideMonitor=nil;
    [popup.parentWindow removeChildWindow:popup];
    [popup orderOut:nil];
    self.field=nil;
    [self commitName:name];
}
- (void)controlTextDidEndEditing:(NSNotification *)note {
    if (note.object==self.field) [self commitName:[self editedName]];
}
- (void)windowDidResignKey:(NSNotification *)note {
    if (note.object==self.popup) [self commitName:[self editedName]];
}
- (void)selectionChanged { [self finish:"selection changed" cancel:NO]; }
- (void)checkEditorAnchor {
    if (self.popup && !NSEqualPoints(self.editorAnchor,[self convertPoint:NSZeroPoint toView:nil]))
        [self finish:"header moved" cancel:NO];
}
- (void)clipChanged:(NSNotification *)note { [self checkEditorAnchor]; }
- (void)keyWindowChanged:(NSNotification *)note {
    if (note.object!=self.popup && note.object!=self.popup.parentWindow)
        [self finish:"other key window" cancel:NO];
}
- (void)appDeactivated:(NSNotification *)note { [self finish:"app deactivated" cancel:NO]; }
- (void)parentClosing:(NSNotification *)note { [self finish:"parent closing" cancel:NO]; }
- (void)viewWillMoveToWindow:(NSWindow *)window {
    if (self.popup && window!=self.window) [self finish:"header detached" cancel:NO];
    [super viewWillMoveToWindow:window];
}
- (BOOL)control:(NSControl *)control textView:(NSTextView *)view doCommandBySelector:(SEL)sel {
    if (sel==@selector(cancelOperation:)) [self finish:"Escape" cancel:YES];
    else if (sel==@selector(insertNewline:)) [self finish:"Enter" cancel:NO];
    else return NO;
    return YES;
}
- (void)choose:(NSButton *)button {
    [self finish:"swatch" cancel:NO];
    if (self.strip.invoke) self.strip.invoke([NSString stringWithFormat:@"group/color/%@/%ld",self.groupID,(long)button.tag]);
}
- (void)act:(NSButton *)button {
    [self finish:([button.identifier isEqual:@"delete"] ? "delete" : "ungroup") cancel:NO];
    [self send:button.identifier];
}
- (void)focusName {
    if ([self.popup makeFirstResponder:self.field]) [self.field selectText:nil];
}
- (void)windowDidBecomeKey:(NSNotification *)note {
    if (note.object==self.popup && !self.field.currentEditor) [self focusName];
}
- (void)editGroup {
    if (!self.window || self.popup) return;
    NSPoint anchor=[self.window convertPointToScreen:[self convertPoint:NSMakePoint(0,-4) toView:nil]];
    NSRect frame=NSMakeRect(anchor.x,anchor.y-150,208,150);
    NSRect screen=self.window.screen.visibleFrame;
    frame.origin.x=MAX(NSMinX(screen),MIN(frame.origin.x,NSMaxX(screen)-208));
    FPGroupPanel *popup=[[FPGroupPanel alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskBorderless
        backing:NSBackingStoreBuffered defer:NO];
    self.editorAnchor=[self convertPoint:NSZeroPoint toView:nil];
    self.originalName=self.name;
    self.popup=popup;
    popup.delegate=self;
    popup.releasedWhenClosed=NO;
    popup.hasShadow=YES;
    popup.opaque=NO;
    popup.backgroundColor=NSColor.clearColor;
    popup.appearance=self.effectiveAppearance;
    NSVisualEffectView *panel=[[NSVisualEffectView alloc] initWithFrame:NSMakeRect(0,0,208,150)];
    panel.material=NSVisualEffectMaterialMenu;
    panel.state=NSVisualEffectStateActive;
    panel.wantsLayer=YES;
    panel.layer.cornerRadius=8;
    panel.layer.masksToBounds=YES;
    popup.contentView=panel;
    NSTextField *field=[[NSTextField alloc] initWithFrame:NSMakeRect(12,118,184,24)];
    self.field=field;
    field.usesSingleLineMode=YES;
    field.font=[NSFont menuFontOfSize:0];
    field.stringValue=self.name;
    field.delegate=self;
    field.accessibilityLabel=label(@"Edit group name",@"그룹 이름 편집");
    [panel addSubview:field];
    NSTextField *caption=[NSTextField labelWithString:label(@"Group color",@"그룹 색상")];
    caption.font=field.font;
    caption.frame=NSMakeRect(12,92,184,20);
    [panel addSubview:caption];
    NSArray *names=fpColorNames();
    for (NSInteger i=0;i<8;i++) {
        FPSwatch *b=[[FPSwatch alloc] initWithFrame:NSMakeRect(12+i*16,70,16,16)];
        b.bordered=NO; b.tag=i; b.target=self; b.action=@selector(choose:);
        b.accessibilityLabel=names[i]; b.toolTip=names[i];
        b.state=i==self.color ? NSControlStateValueOn : NSControlStateValueOff;
        [panel addSubview:b];
    }
    NSBox *line=[[NSBox alloc] initWithFrame:NSMakeRect(6,61,196,1)];
    line.boxType=NSBoxSeparator;
    [panel addSubview:line];
    for (NSString *op in @[@"ungroup",@"delete"]) {
        BOOL remove=[op isEqual:@"delete"];
        FPMenuButton *b=[[FPMenuButton alloc] initWithFrame:NSMakeRect(4,remove ? 4 : 30,200,26)];
        b.title=remove ? label(@"Delete group",@"그룹 삭제") : label(@"Ungroup",@"그룹 해제");
        b.identifier=op; b.target=self; b.action=@selector(act:);
        [panel addSubview:b];
    }
    // An explicit rename can start with a right click in an inactive app.
    if (!NSApp.active && ![NSProcessInfo.processInfo.arguments containsObject:@"--smoke-test"]) fp_activate();
    popup.initialFirstResponder=field;
    [self.window addChildWindow:popup ordered:NSWindowAbove];
    NSNotificationCenter *center=NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(keyWindowChanged:) name:NSWindowDidBecomeKeyNotification object:nil];
    NSClipView *clip=self.enclosingScrollView.contentView;
    clip.postsBoundsChangedNotifications=YES;
    [center addObserver:self selector:@selector(clipChanged:) name:NSViewBoundsDidChangeNotification object:clip];
    [center addObserver:self selector:@selector(appDeactivated:) name:NSApplicationDidResignActiveNotification object:NSApp];
    [center addObserver:self selector:@selector(parentClosing:) name:NSWindowWillCloseNotification object:self.window];
    [popup makeKeyAndOrderFront:nil];
    if (self.popup!=popup) return;
    [self focusName];
    __weak FPGroupHeader *weakHeader=self;
    self.outsideMonitor=[NSEvent addLocalMonitorForEventsMatchingMask:
        NSEventMaskLeftMouseDown|NSEventMaskRightMouseDown|NSEventMaskOtherMouseDown
        handler:^NSEvent *(NSEvent *event) {
            FPGroupHeader *header=weakHeader;
            if (event.window && event.window!=header.popup) [header finish:"outside click" cancel:NO];
            return event;
        }];
}
// The tens digit identifies automatic opening (2) or right-click reopening (3).
- (int)checkFocus:(int)base loggedSkip:(BOOL *)loggedSkip {
    if (!self.popup) return base;
    NSText *editor=self.field.currentEditor;
    if (NSApp.active) {
        if (!self.popup.canBecomeKeyWindow) return base+1;
        if (!self.popup.isKeyWindow) return base+3;
        if (!editor) return base+4;
        if (self.popup.firstResponder!=editor) return base+5;
    } else if (!*loggedSkip) {
        fprintf(stderr,"Tab group editor focus not checked: app inactive\n");
        *loggedSkip=YES;
    }
    if (![(editor.string ?: self.field.stringValue) isEqual:self.name]) return base+6;
    if (editor && !NSEqualRanges(editor.selectedRange,NSMakeRange(0,self.name.length))) return base+7;
    return 0;
}
// Match editedName's input source even when AppKit has no field editor.
- (NSTextView *)setSmokeName:(NSString *)name {
    NSTextView *editor=(NSTextView *)self.field.currentEditor;
    if (editor) editor.string=name;
    else self.field.stringValue=name;
    return editor;
}
- (int)checkEditorWithSelection:(void (^)(void))selectTab {
    NSString *original=self.name;
    BOOL loggedSkip=NO;
    int failure=[self checkFocus:20 loggedSkip:&loggedSkip];
    if (failure) return failure;
    [self setSmokeName:@"Blur"];
    [self windowDidResignKey:[NSNotification notificationWithName:NSWindowDidResignKeyNotification object:self.popup]];
    [self keyWindowChanged:[NSNotification notificationWithName:NSWindowDidBecomeKeyNotification object:self.window]];
    if (!self.popup) return 20;
    if (![self.name isEqual:@"Blur"]) return 40;
    NSTextView *editor=[self setSmokeName:@"Cancel"];
    [self control:self.field textView:editor doCommandBySelector:@selector(cancelOperation:)];
    if (self.popup) return 28;
    if (![self.name isEqual:original]) return 29;

    NSEvent *event=[NSEvent mouseEventWithType:NSEventTypeRightMouseDown location:NSZeroPoint
        modifierFlags:0 timestamp:0 windowNumber:self.window.windowNumber context:nil
        eventNumber:1 clickCount:1 pressure:1];
    [self rightMouseDown:event];
    failure=[self checkFocus:30 loggedSkip:&loggedSkip];
    if (failure) return failure;
    editor=[self setSmokeName:@"  A/B  "];
    [self control:self.field textView:editor doCommandBySelector:@selector(insertNewline:)];
    if (self.popup) return 38;
    if (![self.name isEqual:@"  A/B  "]) return 39;

    [self.strip layoutSubtreeIfNeeded];
    if (![self accessibilityPerformShowMenu] || !self.popup) return 43;
    failure=[self checkFocus:30 loggedSkip:&loggedSkip];
    if (failure) return failure;
    [self setSmokeName:@"Selection"];
    selectTab();
    if (self.popup || ![self.name isEqual:@"Selection"]) return 41;
    [self.strip layoutSubtreeIfNeeded];
    [self editGroup];
    if (!self.popup) return 30;
    [self setSmokeName:@"  A/B  "];
    NSPanel *other=[NSPanel new];
    [self keyWindowChanged:[NSNotification notificationWithName:NSWindowDidBecomeKeyNotification object:other]];
    if (self.popup || ![self.name isEqual:@"  A/B  "]) return 42;
    return 0;
}
@end
