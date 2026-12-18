// Included after FPCell so its private drawing state stays local to strip.m.
static NSColor *tabInk(void) {
    return [NSColor colorWithName:nil dynamicProvider:^NSColor *(NSAppearance *appearance) {
        BOOL dark=[[appearance bestMatchFromAppearancesWithNames:
            @[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
        return dark ? NSColor.whiteColor : NSColor.blackColor;
    }];
}

static void drawTabBackground(FPCell *cell) {
    CGFloat width=NSWidth(cell.bounds);
    if (cell.tintIndex) {
        BOOL dark=[[NSAppearance.currentDrawingAppearance bestMatchFromAppearancesWithNames:
            @[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]] isEqual:NSAppearanceNameDarkAqua];
        NSBezierPath *path=cell.group ?
            [NSBezierPath bezierPathWithRoundedRect:NSMakeRect(2,7,width-4,24) xRadius:5 yRadius:5] :
            [NSBezierPath bezierPathWithRect:cell.bounds];
        [fpPalette(cell.tintIndex-1,dark) setFill];
        [path fill];
        if (cell.selectedTab) {
            [[NSColor.whiteColor colorWithAlphaComponent:(dark ? .10 : .50)] setFill];
            [path fill];
        }
        if (cell.hovering) {
            [[NSColor.labelColor colorWithAlphaComponent:.05] setFill];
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
        if (cell.selectedTab || cell.hovering) {
            [(cell.selectedTab ? gray(255,44) : [NSColor.labelColor colorWithAlphaComponent:.08]) setFill];
            [chip fill];
            [[NSColor.labelColor colorWithAlphaComponent:.14] setStroke]; [chip stroke];
        }
    } else {
        fill(cell.bounds,cell.selectedTab ? gray(255,44) : cell.hovering ? gray(230,55) : gray(240,30));
        separator(width-1);
        if (!cell.selectedTab) fill(NSMakeRect(0,37,width,1),gray(219,64));
    }
}

static NSImage *tabSwatch(NSInteger index) {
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
