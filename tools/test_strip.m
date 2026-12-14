// clang -fobjc-arc -framework AppKit tools/test_strip.m -o /tmp/test_strip
#import "../src/strip.m"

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

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSWindow *window=[[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,960,120)
            styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskFullSizeContentView backing:NSBackingStoreBuffered defer:NO];
        window.titlebarAppearsTransparent=YES;
        window.titleVisibility=NSWindowTitleHidden;
        FPStrip *strip=[[FPStrip alloc] initWithFrame:NSMakeRect(0,82,960,38)];
        window.contentView.wantsLayer=YES;
        [window.contentView addSubview:strip];
        [window orderBack:nil];
        [window.contentView layoutSubtreeIfNeeded];
        NSArray *names=@[@"한국어 제목 – Figma",@"Design System – Figma",@"📱 모바일 디자인",
                         @"★ 프로젝트 작업중",@"탭 테스트",@"Document",@"Slides"];
        strip.invoke=^(NSString *command){ (void)command; };
        for (NSUInteger i=0;i<names.count;i++)
            [strip update:@(i).stringValue title:names[i] icon:@"◆" ram:@"334 MiB" active:i==0];
        checkTitles(strip,names);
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
