// clang -fobjc-arc -framework AppKit -framework WebKit -framework CoreGraphics tools/test_strip.m src/groups.m -o /tmp/test_strip
#import "../src/strip.m"
#import "test_exit.h"

void fp_register_strip(FPStrip *strip) { (void)strip; }
void fp_activate(void) {}

// Keep the real responder chain without opening an interactive menu.
@interface TestStrip : FPStrip
@end
@implementation TestStrip
- (NSMenu *)menuForTab:(FPCell *)tab { return [NSMenu new]; }
@end

static void checkCloseButton(FPStrip *strip) {
    NSMutableArray *commands=[NSMutableArray array];
    strip.invoke=^(NSString *command){ [commands addObject:command]; };
    for (FPCell *tab in [strip.cells subarrayWithRange:NSMakeRange(0,2)]) {
        NSButton *close=tab.closeButton;
        NSPoint point=[close convertPoint:NSMakePoint(10,10) toView:nil];
        NSEvent *(^mouse)(NSEventType)=^NSEvent *(NSEventType type){
            return [NSEvent mouseEventWithType:type location:point modifierFlags:0
                timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:strip.window.windowNumber
                context:nil eventNumber:1 clickCount:1 pressure:1];
        };
        NSEvent *right=mouse(NSEventTypeRightMouseDown);
        [tab mouseEntered:right];
        NSView *hit=[strip.window.contentView hitTest:point];
        NSCAssert(hit==close, @"Missed close button for %@",tab.key);
        [hit rightMouseDown:right];
        NSCAssert([commands isEqual:@[[@"group/context/" stringByAppendingString:tab.key]]],
                  @"Unexpected context commands: %@",commands);
        [commands removeAllObjects];
        [NSApp postEvent:mouse(NSEventTypeLeftMouseUp) atStart:YES];
        [hit mouseDown:mouse(NSEventTypeLeftMouseDown)];
        NSCAssert([commands isEqual:@[close.identifier]], @"Unexpected close commands: %@",commands);
        [commands removeAllObjects];
        [tab mouseExited:right];
    }
}

// Inspect the title region only, excluding icon, separator and RAM.
static void checkTitles(FPStrip *strip, NSArray<NSString *> *names) {
    [strip layoutSubtreeIfNeeded];
    NSCAssert(NSMinY(strip.scroll.contentView.bounds)==0, @"Tab strip scrolled vertically");
    NSBitmapImageRep *image=[strip bitmapImageRepForCachingDisplayInRect:strip.bounds];
    [strip cacheDisplayInRect:strip.bounds toBitmapImageRep:image];
    CGFloat scale=image.pixelsWide/NSWidth(strip.bounds);
    NSUInteger visible=0;
    for (FPCell *tab in strip.cells) {
        NSCAssert([tab.name isEqual:names[tab.key.integerValue]], @"Title changed for %@",tab.key);
        NSRect frame=[strip convertRect:tab.bounds fromView:tab];
        if (!NSContainsRect(strip.scroll.frame,frame)) continue;
        NSInteger left=(NSMinX(frame)+32)*scale;
        CGFloat low=1, high=0;
        for (NSInteger x=left;x<left+30*scale;x++) {
            for (NSInteger y=9*scale;y<29*scale;y++) {
                NSColor *pixel=[[image colorAtX:x y:y] colorUsingColorSpace:NSColorSpace.genericGrayColorSpace];
                low=MIN(low,pixel.whiteComponent);
                high=MAX(high,pixel.whiteComponent);
            }
        }
        NSCAssert(high-low>0.1, @"Missing title pixels for %@",tab.key);
        visible++;
    }
    NSCAssert(visible>=4, @"Missing visible tabs");
}

static int menuFlags;
static int testFlags(const char *key) { (void)key; return menuFlags; }

static void checkMenuColors(FPStrip *strip,FPCell *cell,BOOL pinned) {
    NSMenu *menu=[strip menuForTab:cell];
    NSArray *ops=[strip commands:menu];
    NSUInteger index=[ops indexOfObject:@"tab-color"];
    NSCAssert(index!=NSNotFound && index>0 && index+1<ops.count,@"Missing Tab Color");
    NSCAssert([ops[index-1] isEqual:(pinned ? (menuFlags ? @"reload" : @"-") : @"add-group")],@"Wrong position");
    NSCAssert([ops[index+1] isEqual:@"set-alias"],@"Missing alias editor");
    NSUInteger next=index+2;
    if (cell.alias) {
        NSString *clear=[NSString stringWithFormat:@"alias/%@/",cell.key];
        NSCAssert([[menu itemAtIndex:next].representedObject isEqual:clear],@"Wrong alias target");
        next++;
    }
    NSCAssert([ops[next] isEqual:menuFlags ? @"browser" : @"-"],@"Unexpected next item");
    NSCAssert([ops containsObject:@"add-group"]!=pinned,@"Wrong group visibility");
    NSMenu *sub=[menu itemAtIndex:index].submenu;
    NSCAssert(sub.numberOfItems==10 && [sub itemAtIndex:1].separatorItem,@"Bad palette");
    for (NSInteger i=0;i<=8;i++) {
        NSMenuItem *choice=[sub itemAtIndex:i ? i+1 : 0];
        NSString *command=[NSString stringWithFormat:@"group/tab-color/%@/%ld",cell.key,(long)i];
        NSCAssert([choice.representedObject isEqual:command] && choice.image &&
                  choice.state==(i==cell.tintIndex),@"Wrong color command");
    }
    for (NSMenu *m in @[menu,sub]) {
        BOOL separator=YES;
        for (NSMenuItem *item in m.itemArray) {
            NSCAssert(!separator || !item.separatorItem,@"Unexpected separator");
            separator=item.separatorItem;
        }
        NSCAssert(!separator,@"Trailing separator");
    }
}

static CGFloat relativeLuminance(NSColor *color) {
    CGFloat rgb[4];
    [color getComponents:rgb];
    for (int i=0;i<3;i++)
        rgb[i]=rgb[i]<=.04045 ? rgb[i]/12.92 : pow((rgb[i]+.055)/1.055,2.4);
    return .2126*rgb[0]+.7152*rgb[1]+.0722*rgb[2];
}

static NSColor *backgroundPixel(FPCell *cell) {
    NSBitmapImageRep *bitmap=[[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
        pixelsWide:NSWidth(cell.bounds) pixelsHigh:38 bitsPerSample:8 samplesPerPixel:4
        hasAlpha:YES isPlanar:NO colorSpaceName:NSCalibratedRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext=[NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    if (cell.group && !cell.tintIndex) {
        NSCAssert(bitmap.pixelsWide>100,@"Grouped RAM label hidden");
        [NSGraphicsContext saveGraphicsState];
        CGContextTranslateCTM(NSGraphicsContext.currentContext.CGContext,
                              NSMinX(cell.group.frame)-NSMinX(cell.frame),0);
        [cell.group drawRect:cell.group.bounds];
        [NSGraphicsContext restoreGraphicsState];
    }
    if (cell.warning) [cell drawRect:cell.bounds];
    else drawTabBackground(cell);
    if (cell.warning && bitmap.pixelsWide>100) {
        NSInteger right=bitmap.pixelsWide-27;
        NSCAssert([[bitmap colorAtX:right+1 y:19] isEqual:[bitmap colorAtX:right+6 y:19]],
                  @"Unexpected RAM background on %@",cell.key);
        NSColor *expected=[ramInk(cell,nil) colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        NSColor *background=[[bitmap colorAtX:right+1 y:19] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        CGFloat fg=relativeLuminance(expected),bg=relativeLuminance(background);
        CGFloat ratio=(MAX(fg,bg)+.05)/(MIN(fg,bg)+.05);
        CGFloat hue=expected.hueComponent*360;
        NSCAssert(hue>=25 && hue<=35,@"Unexpected warning hue %@",expected);
        NSCAssert(ratio>=4.5,@"Contrast %.3f for %@ on %@",ratio,expected,background);
        BOOL orange=NO;
        for (NSInteger x=bitmap.pixelsWide-75;x<bitmap.pixelsWide-27;x++) {
            for (NSInteger y=12;y<26;y++) {
                NSColor *pixel=[[bitmap colorAtX:x y:y] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
                if (fabs(pixel.redComponent-expected.redComponent)<.10 &&
                    fabs(pixel.greenComponent-expected.greenComponent)<.10 &&
                    fabs(pixel.blueComponent-expected.blueComponent)<.10)
                    orange=YES;
            }
        }
        NSCAssert(orange,@"No orange RAM glyphs on %@",cell.key);
    }
    [NSGraphicsContext restoreGraphicsState];
    return [[bitmap colorAtX:15 y:19] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
}

static CGFloat luma(NSColor *pixel) {
    return .2126*pixel.redComponent+.7152*pixel.greenComponent+.0722*pixel.blueComponent;
}

static void checkPixel(FPCell *cell,NSColor *expected) {
    NSColor *actual=backgroundPixel(cell);
    expected=[expected colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    NSCAssert(fabs(actual.redComponent-expected.redComponent)<.02 &&
              fabs(actual.greenComponent-expected.greenComponent)<.02 &&
              fabs(actual.blueComponent-expected.blueComponent)<.02,@"%@ expected %@",actual,expected);
}

static void checkTabColors(NSWindow *window) {
    FPStrip *strip=[[FPStrip alloc] initWithFrame:NSMakeRect(0,0,960,38)];
    [window.contentView addSubview:strip];
    strip.flags=testFlags;
    [strip update:@"pin" title:@"★ Pin" icon:@"◆" ram:@"—" active:NO];
    [strip update:@"doc" title:@"Doc" icon:@"◆" ram:@"—" active:NO];
    [strip update:@"chip" title:@"Chip" icon:@"◆" ram:@"—" active:NO];
    [strip update:@"plain" title:@"Plain" icon:@"◆" ram:@"—" active:NO];
    [strip applyGroups:@"pin:5\ndoc:5\nchip:5 g 0 1 Test\nplain" edit:@""];
    [strip layoutSubtreeIfNeeded];
    NSCAssert(![[strip commands:[strip homeMenu]] containsObject:@"tab-color"],@"Home has color");
    for (NSNumber *flags in @[@0,@3]) {
        menuFlags=flags.intValue;
        for (FPCell *cell in strip.cells) checkMenuColors(strip,cell,[cell.key isEqual:@"pin"]);
    }
    NSCAssert(![[strip commands:[strip homeMenu]] containsObject:@"set-alias"],@"Home has alias");
    [strip update:@"doc" title:@"Doc" alias:@"★ Local" icon:@"◆" ram:@"◌" warning:0 active:NO];
    FPCell *doc=[strip lookup:@"doc"];
    checkMenuColors(strip,doc,NO);
    NSCAssert([doc.alias isEqual:@"★ Local"] && [doc.toolTip hasPrefix:@"Doc  ·  "],@"Wrong alias");
    [strip update:@"doc" title:@"Renamed" alias:@"★ Local" icon:@"◆" ram:@"23 MB" warning:0 active:NO];
    NSCAssert([doc.toolTip isEqual:@"Renamed  ·  23 MB"],@"Stale tooltip");
    [strip update:@"doc" title:@"Doc" icon:@"◆" ram:@"—" active:NO];
    NSCAssert(!doc.alias,@"Alias not cleared");
    [strip lookup:@"pin"].frame=NSMakeRect(0,0,38,38);
    NSCAssert([strip lookup:@"chip"].group && strip.cells.count==4,@"Missing grouped cell");
    for (NSString *theme in @[NSAppearanceNameAqua,NSAppearanceNameDarkAqua]) {
        [[NSAppearance appearanceNamed:theme] performAsCurrentDrawingAppearance:^{
            BOOL dark=[theme isEqual:NSAppearanceNameDarkAqua];
            for (FPCell *cell in strip.cells) {
                BOOL plain=[cell.key isEqual:@"plain"];
                checkPixel(cell,plain ? gray(240,30) : fpPalette(4,dark));
                for (int selected=0;selected<=1;selected++) {
                    cell.selectedTab=selected;
                    updateCaption(cell,cell.name,cell.alias,cell.symbol,@"3072 MiB",3);
                    NSCAssert([cell.toolTip containsString:@"3 GiB"],@"Missing warning %@",theme);
                    NSInteger original=cell.tintIndex;
                    for (NSInteger tint=plain ? 0 : 1;tint<=(plain ? 0 : 8);tint++) {
                        cell.tintIndex=tint;
                        for (int hover=0;hover<=1;hover++) {
                            cell.hovering=hover;
                            backgroundPixel(cell);
                        }
                        cell.hovering=NO;
                    }
                    if (cell.group) {
                        FPGroupHeader *group=cell.group;
                        NSInteger color=group.color;
                        BOOL active=group.activeGroup;
                        group.appearance=[NSAppearance appearanceNamed:theme];
                        group.activeGroup=selected;
                        cell.tintIndex=0;
                        for (NSInteger index=0;index<8;index++) {
                            group.color=index;
                            backgroundPixel(cell);
                            cell.hovering=YES;
                            backgroundPixel(cell);
                            cell.hovering=NO;
                        }
                        group.color=color;
                        group.activeGroup=active;
                        group.appearance=nil;
                    }
                    cell.tintIndex=original;
                    updateCaption(cell,cell.name,cell.alias,cell.symbol,@"3072 MiB",0);
                    NSCAssert(![cell.toolTip containsString:@"3 GiB"],@"Stale warning");
                }
                cell.selectedTab=NO;
                if (plain) continue;
                NSColor *ink=[cell.closeButton.contentTintColor colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
                NSCAssert(ink.alphaComponent==1 && (dark ? ink.redComponent>.95 : ink.redComponent<.1),@"Low contrast %@ %@",theme,ink);
                for (NSInteger tint=1;tint<=8;tint++) {
                    cell.tintIndex=tint;
                    CGFloat idle=luma(backgroundPixel(cell));
                    cell.selectedTab=YES;
                    CGFloat active=luma(backgroundPixel(cell));
                    cell.selectedTab=NO;
                    NSCAssert(active>idle+.025,@"Dim active tab %@ %@ %ld",theme,cell.key,(long)tint);
                }
                cell.tintIndex=5;
                cell.hovering=YES;
                checkPixel(cell,[fpPalette(4,dark) blendedColorWithFraction:.05 ofColor:ink]);
                cell.hovering=NO;
            }
        }];
    }
    [strip removeFromSuperview];
}

static void checkAliasEditor(void) {
    for (NSString *title in @[@"★ – Figma",@"★ - Figma",@"★ | Figma",@"★ ",@""]) {
        NSString *expected=title.length>2 ? [title substringFromIndex:2] : title;
        NSCAssert([aliasEditorValue(title,nil) isEqual:expected],@"Bad file name for %@",title);
    }
    NSCAssert([aliasEditorValue(@"★ Draft – Figma",nil) isEqual:@"Draft"],@"Pinned file");
    NSCAssert([aliasEditorValue(@"★ Draft",@"X") isEqual:@"X"],@"Missing alias prefix");
    NSCAssert([aliasEditorValue(@"★ Draft",@"★ Local – Figma") isEqual:@"Local – Figma"],@"Pinned alias");
    NSCAssert([aliasEditorValue(@"Draft",@"★ Local") isEqual:@"★ Local"],@"Literal star");
}

bool fp_preview_current(const char *key,const char *label) {
    return !strcmp(key,"1") && !strcmp(label,"live");
}

static void checkSnapshots(void) {
    NSCAssert(periodicTarget(YES,YES,NO,NO),@"Visible selection");
    NSCAssert(!periodicTarget(NO,YES,NO,NO),@"Inactive app");
    NSCAssert(!periodicTarget(YES,NO,NO,NO),@"Invisible window");
    NSCAssert(!periodicTarget(YES,YES,YES,NO),@"Minimized window");
    NSCAssert(!periodicTarget(YES,YES,NO,YES),@"Hidden tab");
    NSImage *image=[[NSImage alloc] initWithSize:NSMakeSize(20,10)];
    for (int i=0;i<41;i++) {
        NSString *key=@(i).stringValue;
        finishSnapshot(key,beginSnapshot(key),image);
    }
    NSCAssert(snapshots.count==40 && !snapshots[@"0"] && snapshots[@"1"],@"Eviction");
    NSObject *late=beginSnapshot(@"1");
    finishSnapshot(@"1",beginSnapshot(@"1"),nil);
    NSCAssert(snapshots[@"1"]==image,@"Failed capture replaced image");
    NSImage *other=[[NSImage alloc] initWithSize:NSMakeSize(10,10)];
    NSURL *url=[NSURL URLWithString:@"https://www.figma.com/"];
    completePreview(@"1",@"live",late,url,other);
    NSCAssert(snapshots[@"1"]==image,@"Superseded request");
    completePreview(@"1",@"live",beginSnapshot(@"1"),[NSURL URLWithString:@"about:blank"],other);
    NSCAssert(snapshots[@"1"]==image,@"Blank page replaced image");
    completePreview(@"1",@"old",beginSnapshot(@"1"),url,other);
    NSCAssert(snapshots[@"1"]==image,@"Replaced renderer");
    completePreview(@"1",@"live",beginSnapshot(@"1"),url,other);
    NSCAssert(snapshots[@"1"]==other,@"Live renderer");
    late=beginSnapshot(@"1");
    fp_forget_preview("1");
    finishSnapshot(@"1",late,image);
    NSCAssert(!snapshots[@"1"] && snapshots.count==39,@"Closed tab returned");
    for (NSString *key in snapshots.allKeys) fp_forget_preview(key.UTF8String);
}

static void checkPreviews(FPStrip *strip) {
    FPCell *active=strip.cells[0],*first=strip.cells[1],*next=strip.cells[2];
    FPCell *sample=[FPCell new];
    sample.name=@"★ File – Figma"; sample.alias=@"★ Local"; sample.ram=@"◌";
    NSArray *expected=@[@"Local",@"File",localized(@"Deep sleep",@"깊은 절전")];
    NSCAssert([previewLines(sample) isEqual:expected],@"Alias or sleep");
    sample.ram=@"⚠";
    NSCAssert([previewLines(sample).lastObject isEqual:localized(@"Tab crashed",@"탭 충돌")],@"Crash");
    NSCAssert([previewLines(first).lastObject isEqual:@"RAM · 334 MiB"],@"RAM");
    NSCAssert(checkPreviewPanel(),@"Panel smoke");
    NSEvent *event=[NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSZeroPoint
        modifierFlags:0 timestamp:0 windowNumber:strip.window.windowNumber context:nil
        eventNumber:1 clickCount:1 pressure:1];
    [active mouseEntered:event];
    NSCAssert(!previewTimer && !previewPanel,@"Selected tab");
    [active mouseExited:event];
    NSClipView *clip=strip.scroll.contentView;
    NSPoint origin=clip.bounds.origin;
    [clip setBoundsOrigin:NSMakePoint(NSMidX(first.frame),origin.y)];
    NSCAssert(NSMinX(first.visibleRect)>0,@"Partially clipped tab");
    [first mouseEntered:event];
    [previewTimer fire];
    NSRect edge=[strip.window convertRectToScreen:[clip convertRect:clip.bounds toView:nil]];
    NSCAssert(previewPanel.visible && fabs(NSMinX(previewPanel.frame)-NSMinX(edge)+1)<1,@"Clipped anchor");
    CGEventRef wheel=CGEventCreateScrollWheelEvent(NULL,kCGScrollEventUnitPixel,2,0,1);
    [NSApp sendEvent:[NSEvent eventWithCGEvent:wheel]];
    CFRelease(wheel);
    NSCAssert(!previewPanel && !previewMonitor,@"Scroll dismissal");
    [clip setBoundsOrigin:origin];
    [first mouseExited:event];
    [first mouseEntered:event];
    NSCAssert(!previewPanel && previewTimer && !first.toolTip,@"Delay");
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.7]];
    NSCAssert(previewPanel.visible && !previewPanel.keyWindow,@"Delayed panel");
    NSBox *box=(NSBox *)previewPanel.contentView;
    NSTextField *empty=box.contentView.subviews.firstObject;
    NSCAssert([empty.stringValue isEqual:localized(@"No preview",@"미리보기 없음")],@"Placeholder");
    NSImage *image=[[NSImage alloc] initWithSize:NSMakeSize(320,180)];
    finishSnapshot(first.key,beginSnapshot(first.key),image);
    box=(NSBox *)previewPanel.contentView;
    NSCAssert([box.contentView.subviews.firstObject isKindOfClass:NSImageView.class],@"Image");
    [first mouseExited:event];
    fp_forget_preview(first.key.UTF8String);
    NSCAssert(!previewPanel && first.toolTip,@"Exit");
    [next mouseEntered:event];
    NSCAssert(previewPanel.visible && previewCell==next,@"Immediate handoff");
    [next menuForEvent:event];
    NSCAssert(!previewPanel,@"Context menu");
    [next mouseExited:event];
    [next mouseEntered:event];
    [previewTimer fire];
    NSCAssert(previewPanel.visible,@"Before click");
    [next mouseDown:event];
    NSCAssert(!previewPanel,@"Click");
    [next mouseExited:event];
    [first mouseEntered:event];
    [previewTimer fire];
    NSCAssert(previewPanel.visible,@"Before drag");
    [strip dragCell:first event:event];
    NSCAssert(!previewPanel,@"Drag");
    [first mouseExited:event];
}

// Tabs > Tab Previews off: no panel, tooltips back, captures gone; on again
// hides the tooltip for the next preview.
static void checkPreviewToggle(FPStrip *strip) {
    FPCell *first=strip.cells[1];
    NSString *name=first.name, *ram=first.ram;
    NSEvent *event=[NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSZeroPoint
        modifierFlags:0 timestamp:0 windowNumber:strip.window.windowNumber context:nil
        eventNumber:1 clickCount:1 pressure:1];
    finishSnapshot(first.key,beginSnapshot(first.key),[[NSImage alloc] initWithSize:NSMakeSize(320,180)]);
    [first mouseEntered:event];
    [previewTimer fire];
    NSCAssert(previewPanel.visible && !first.toolTip && !first.closeButton.toolTip,@"Preview before toggle");
    fp_set_tab_previews(false,false);
    NSCAssert(!previewPanel && !previewTimer && !previewMonitor,@"Toggle off closes the preview");
    NSCAssert([first.toolTip isEqual:first.captionHint] && first.closeButton.toolTip.length,@"Toggle off restores tooltips");
    NSCAssert(!snapshots.count && !fp_preview_count(),@"Toggle off clears images");
    [first mouseExited:event];
    [first mouseEntered:event];
    NSCAssert(!previewTimer && !previewPanel && [first.toolTip isEqual:first.captionHint],@"Hover while off");
    [strip update:first.key title:name icon:@"◆" ram:@"512 MiB" active:NO];
    NSCAssert([first.toolTip containsString:@"512 MiB"],@"Caption update while off and hovering");
    [first mouseExited:event];
    fp_set_tab_previews(true,false);
    [first mouseEntered:event];
    NSCAssert((previewTimer || previewPanel.visible) && !first.toolTip,@"Hover after toggle on");
    [first mouseExited:event];
    [strip update:first.key title:name icon:@"◆" ram:ram active:NO];
}

int main(void) {
    @autoreleasepool {
        fp_test_exit_quietly();
        checkAliasEditor();
        [NSApplication sharedApplication];
        NSWindow *window=[[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,960,120)
            styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskFullSizeContentView backing:NSBackingStoreBuffered defer:NO];
        window.titlebarAppearsTransparent=YES;
        window.titleVisibility=NSWindowTitleHidden;
        FPStrip *strip=[[TestStrip alloc] initWithFrame:NSMakeRect(0,82,960,38)];
        window.contentView.wantsLayer=YES;
        [window.contentView addSubview:strip];
        [window orderBack:nil];
        checkTabColors(window);
        [window.contentView layoutSubtreeIfNeeded];
        NSArray *names=@[@"한국어 제목 – Figma",@"Design System – Figma",@"📱 모바일 디자인",
                         @"★ 프로젝트 작업중",@"탭 테스트",@"Document",@"Slides"];
        for (NSUInteger i=0;i<names.count;i++)
            [strip update:@(i).stringValue title:names[i] icon:@"◆" ram:@"334 MiB" active:i==0];
        checkTitles(strip,names);
        checkSnapshots();
        checkPreviews(strip);
        checkPreviewToggle(strip);
        checkCloseButton(strip);
        strip.invoke=^(NSString *command){ (void)command; };
        NSEvent *(^mouse)(NSEventType,CGFloat)=^NSEvent *(NSEventType type,CGFloat x){
            return [NSEvent mouseEventWithType:type location:[strip convertPoint:NSMakePoint(x,19) toView:nil] modifierFlags:0
                timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
                context:nil eventNumber:1 clickCount:1 pressure:1];
        };
        FPCell *tab=strip.cells.firstObject;
        for (int pass=0;pass<2;pass++) {
            CGFloat start=pass ? 640 : 161, end=pass ? 161 : 640;
            [NSApp postEvent:mouse(NSEventTypeLeftMouseUp,end) atStart:YES];
            // Repeated drag events used to scroll the strip by the full title bar inset.
            for (int i=0;i<8;i++)
                [NSApp postEvent:mouse(NSEventTypeLeftMouseDragged,end) atStart:YES];
            [strip dragCell:tab event:mouse(NSEventTypeLeftMouseDown,start)];
            NSCAssert(strip.cells[pass ? 0 : 3]==tab, @"Unexpected tab order");
            checkTitles(strip,names);
            for (NSUInteger i=0;i<names.count;i++)
                [strip update:@(i).stringValue title:names[i] icon:@"◆" ram:@"1240 MiB" active:i==0];
            checkTitles(strip,names);
        }
        NSLog(@"Tab titles survived drag in both directions and RAM refresh");
    }
}
