// Included after FPCell so its private drawing state stays local to strip.m.
static NSColor *tabInk(void) {
    return [NSColor colorWithName:nil dynamicProvider:^NSColor *(NSAppearance *appearance) {
        BOOL dark=[[appearance bestMatchFromAppearancesWithNames:
            @[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
        return dark ? NSColor.whiteColor : NSColor.blackColor;
    }];
}

static BOOL darkTabTheme(void) {
    return [[NSAppearance.currentDrawingAppearance bestMatchFromAppearancesWithNames:
        @[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
}

static NSColor *plainTabFill(FPCell *cell) {
    return cell.selectedTab ? gray(255,44) : cell.hovering ? gray(230,55) : gray(240,30);
}

static const CGFloat hoverAlpha=.05;
static CGFloat selectionAlpha(BOOL dark) { return dark ? .10 : .50; }

static CGFloat linearChannel(CGFloat value) {
    return value<=.04045 ? value/12.92 : pow((value+.055)/1.055,2.4);
}

static CGFloat ramLuminance(CGFloat r,CGFloat g,CGFloat b) {
    return .2126*linearChannel(r)+.7152*linearChannel(g)+.0722*linearChannel(b);
}

static NSColor *groupChipFill(FPCell *cell) {
    return cell.selectedTab ? gray(255,44) :
        cell.hovering ? [NSColor.labelColor colorWithAlphaComponent:.08] : nil;
}

static CGFloat tabLuminance(FPCell *cell) {
    BOOL dark=darkTabTheme();
    NSColor *base, *first=nil, *second=nil;
    if (cell.tintIndex) {
        base=fpPalette(cell.tintIndex-1,dark);
        if (cell.selectedTab) first=[NSColor.whiteColor colorWithAlphaComponent:selectionAlpha(dark)];
        if (cell.hovering) second=[NSColor.labelColor colorWithAlphaComponent:hoverAlpha];
    } else if (cell.group) {
        base=fpPalette(cell.group.color,dark);
        first=cell.group.bandOverlay;
        second=groupChipFill(cell);
    } else {
        base=plainTabFill(cell);
    }
    if (first || second) {
        // Composite in the destination RGB space before converting to sRGB for WCAG.
        CGContextRef context=NSGraphicsContext.currentContext.CGContext;
        CGColorSpaceRef rgb=context ? CGBitmapContextGetColorSpace(context) : NULL;
        NSColorSpace *space=rgb && CGColorSpaceGetModel(rgb)==kCGColorSpaceModelRGB ?
            [[NSColorSpace alloc] initWithCGColorSpace:rgb] : NSColorSpace.sRGBColorSpace;
        base=[base colorUsingColorSpace:space];
        CGFloat r=base.redComponent,g=base.greenComponent,b=base.blueComponent;
        for (int i=0;i<2;i++) {
            NSColor *layer=[(i ? second : first) colorUsingColorSpace:space];
            if (!layer) continue;
            CGFloat a=layer.alphaComponent;
            r+=(layer.redComponent-r)*a;
            g+=(layer.greenComponent-g)*a;
            b+=(layer.blueComponent-b)*a;
        }
        base=[NSColor colorWithColorSpace:space components:(CGFloat[]){r,g,b,1} count:4];
    }
    base=[base colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    return ramLuminance(base.redComponent,base.greenComponent,base.blueComponent);
}

static NSColor *ramInk(FPCell *cell,NSColor *ink) {
    if (!cell.warning) return cell.tintIndex ? ink : NSColor.secondaryLabelColor;

    // Start at pure orange (30 degrees), then mix in black or white in 1% steps.
    enum { steps=100 };
    static CGFloat luminance[2*steps];
    static dispatch_once_t once;
    dispatch_once(&once,^{
        for (int i=1;i<2*steps;i++) {
            CGFloat t=(CGFloat)i/steps;
            luminance[i]=ramLuminance(MIN(t,1),t/2,MAX(t-1,0));
        }
    });
    CGFloat bg=tabLuminance(cell)+.05;
    CGFloat best=0;
    int choice=steps;
    for (int distance=0;distance<steps;distance++) {
        for (int sign=-1;sign<=1;sign+=2) {
            int i=steps+sign*distance;
            CGFloat fg=luminance[i]+.05;
            CGFloat contrast=MAX(bg,fg)/MIN(bg,fg);
            if (contrast>best) { best=contrast; choice=i; }
        }
        // Leave a small margin for 8-bit compositing.
        if (best>=4.62) break;
    }
    CGFloat t=(CGFloat)choice/steps;
    return [NSColor colorWithSRGBRed:MIN(t,1) green:t/2 blue:MAX(t-1,0) alpha:1];
}

static void drawTabBackground(FPCell *cell) {
    CGFloat width=NSWidth(cell.bounds);
    if (cell.tintIndex) {
        BOOL dark=darkTabTheme();
        NSBezierPath *path=cell.group ?
            [NSBezierPath bezierPathWithRoundedRect:NSMakeRect(2,7,width-4,24) xRadius:5 yRadius:5] :
            [NSBezierPath bezierPathWithRect:cell.bounds];
        [fpPalette(cell.tintIndex-1,dark) setFill];
        [path fill];
        if (cell.selectedTab) {
            [[NSColor.whiteColor colorWithAlphaComponent:selectionAlpha(dark)] setFill];
            [path fill];
        }
        if (cell.hovering) {
            [[NSColor.labelColor colorWithAlphaComponent:hoverAlpha] setFill];
            [path fill];
        }
        if (cell.group) {
            [[NSColor.labelColor colorWithAlphaComponent:cell.selectedTab ? .65 : .3] setStroke];
            path.lineWidth=cell.selectedTab ? 2 : 1;
            [path stroke];
        } else {
            separator(width-1);
            if (!cell.selectedTab) fill(NSMakeRect(0,37,width,1),gray(219,64));
        }
        return;
    }
    if (cell.group) {
        NSBezierPath *chip=[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(2,7,width-4,24) xRadius:5 yRadius:5];
        NSColor *chipFill=groupChipFill(cell);
        if (chipFill) {
            [chipFill setFill];
            [chip fill];
            [[NSColor.labelColor colorWithAlphaComponent:.14] setStroke]; [chip stroke];
        }
    } else {
        fill(cell.bounds,plainTabFill(cell));
        separator(width-1);
        if (!cell.selectedTab) fill(NSMakeRect(0,37,width,1),gray(219,64));
    }
}

NSImage *tabSwatch(NSInteger index) {
    return [NSImage imageWithSize:NSMakeSize(14,14) flipped:NO drawingHandler:^BOOL(NSRect rect) {
        NSBezierPath *circle=[NSBezierPath bezierPathWithOvalInRect:NSInsetRect(rect,1,1)];
        if (index) {
            [fpPalette(index-1,2) setFill];
            [circle fill];
        } else {
            [NSColor.secondaryLabelColor setStroke];
            [circle moveToPoint:NSMakePoint(3,3)];
            [circle lineToPoint:NSMakePoint(11,11)];
            [circle stroke];
        }
        return YES;
    }];
}

@interface FPStrip (TabCommands)
- (void)add:(NSMenu *)menu text:(NSString *)title command:(NSString *)command;
@end

static void addTabColors(FPStrip *strip, NSMenu *menu, FPCell *tab) {
    NSMenuItem *item=[menu addItemWithTitle:localized(@"Tab Color",@"탭 색상") action:nil keyEquivalent:@""];
    item.representedObject=@"tab-color";
    NSMenu *sub=[NSMenu new];
    item.submenu=sub;
    NSArray *names=fpColorNames();
    for (NSInteger i=0;i<=(NSInteger)names.count;i++) {
        if (i==1) [sub addItem:NSMenuItem.separatorItem];
        [strip add:sub text:i ? names[i-1] : localized(@"None",@"없음")
            command:[NSString stringWithFormat:@"group/tab-color/%@/%ld",tab.key,(long)i]];
        NSMenuItem *choice=sub.itemArray.lastObject;
        choice.image=tabSwatch(i);
        choice.state=i==tab.tintIndex ? NSControlStateValueOn : NSControlStateValueOff;
    }
}
