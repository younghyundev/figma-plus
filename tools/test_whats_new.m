// rustc --edition 2021 --crate-type staticlib -O tools/whats_new_fixture.rs -o /tmp/libwhats_new_fixture.a
// clang -fobjc-arc -Wall -Werror -framework AppKit tools/test_whats_new.m /tmp/libwhats_new_fixture.a -o /tmp/test-whats-new
// Checks when What's New is scheduled, shown and remembered, with the real
// Rust decision and no screen: stand-in windows and a counted presentation
// whose outcome the test chooses, and the real window kept off screen for its
// events and window commands. Pass --screen to also open it over visible
// windows, keep it above them or hidden, and close it with OK, the close
// button, Escape, Return and ⌘W through the window as test_strip.m does.
// AppKit hit-tests the OK button of a window never ordered in, yet its
// sendEvent: drops the mouse-down and the button's tracking needs the window
// on screen; the hosted runners that run test_objc.sh offer no usable
// window, so the real click is checked with --screen only.
#import <AppKit/AppKit.h>
#import "test_exit.h"

static NSMutableDictionary *testDefaults;
static NSBundle *testBundle;
static BOOL usedBefore;
static int presented;
static BOOL useScreen, realPresent, shows=YES;
// Windows the test treats as Figma windows with tabs.
static NSHashTable *tabWindows;
BOOL fp_is_tab_window(NSWindow *candidate) { return [tabWindows containsObject:candidate]; }
// A test process cannot become active or take focus, so it counts requests.
static int focusRequests;
static BOOL present(void);
static BOOL countPresent(void) {
    presented++;
    return useScreen || realPresent ? present() : shows;
}
#define FP_WHATS_NEW_DEFAULTS testDefaults
#define FP_WHATS_NEW_BUNDLE testBundle
#define FP_WHATS_NEW_PRESENT countPresent
#define FP_WHATS_NEW_USED_BEFORE usedBefore
#define FP_WHATS_NEW_FOCUS(w) (focusRequests++)

static int quitting;
int fp_quit_in_progress(void) { return quitting; }

#import "../src/whats_new.m"

// Answers what readyToPresent and chooseHost ask of a window.
@interface StandInWindow : NSObject
@property(getter=isVisible) BOOL visible;
@property(strong) id attachedSheet;
@end
@implementation StandInWindow
@end

static StandInWindow *standIn(BOOL visible, BOOL tab, BOOL sheet) {
    StandInWindow *w=[StandInWindow new];
    w.visible=visible;
    w.attachedSheet=sheet ? [NSObject new] : nil;
    if (tab) [tabWindows addObject:w];
    return w;
}

// Takes the window commands the notes pass on, without minimizing anything.
@interface RecordingHost : NSWindow
@property(strong) NSMutableArray<NSString *> *received;
@end
@implementation RecordingHost
- (void)performMiniaturize:(id)sender { [self.received addObject:@"minimize"]; }
- (void)performZoom:(id)sender { [self.received addObject:@"zoom"]; }
- (void)toggleFullScreen:(id)sender { [self.received addObject:@"full screen"]; }
- (BOOL)validateMenuItem:(NSMenuItem *)item { return hostCommand(item.action) || [super validateMenuItem:item]; }
@end

static NSString *const lastKey=@"FPLastLaunchedVersion";

// Help on main: Troubleshooting alone. muda turns automatic enabling off.
static NSMenu *install(NSString *current, BOOL isolated) {
    [waiting invalidate];
    waiting=nil;
    NSMenu *help=[[NSMenu alloc] initWithTitle:@"Help"];
    help.autoenablesItems=NO;
    [help addItemWithTitle:text(@"Troubleshooting",@"문제 해결") action:nil keyEquivalent:@""].submenu=[NSMenu new];
    fp_install_whats_new(help,current.UTF8String,isolated);
    return help;
}

static void writeNote(NSString *dir, NSString *name, NSData *data) {
    BOOL written=[data writeToFile:[dir stringByAppendingPathComponent:name] atomically:YES];
    assert(written);
    (void)written;
}

static NSData *repeated(NSString *line, NSUInteger count) {
    NSMutableString *text=[NSMutableString stringWithCapacity:line.length*count];
    for (NSUInteger i=0;i<count;i++) [text appendString:line];
    return [text dataUsingEncoding:NSUTF8StringEncoding];
}

static NSEvent *key(NSString *character, NSEventModifierFlags flags, NSInteger number) {
    return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:flags timestamp:0
        windowNumber:number context:nil characters:character charactersIgnoringModifiers:character
        isARepeat:NO keyCode:[character isEqual:@"\033"] ? 53 : 36];
}

static NSEvent *mouse(NSEventType type, NSPoint point, NSInteger number) {
    return [NSEvent mouseEventWithType:type location:point modifierFlags:0
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:number context:nil eventNumber:1
        clickCount:1 pressure:1];
}

// A click at the view's centre through the window's sendEvent:, as AppKit
// delivers it. The release is queued first so the control's tracking ends.
static void click(NSView *view) {
    NSWindow *owner=view.window;
    NSPoint point=[view convertPoint:NSMakePoint(NSMidX(view.bounds),NSMidY(view.bounds)) toView:nil];
    [NSApp postEvent:mouse(NSEventTypeLeftMouseUp,point,owner.windowNumber) atStart:YES];
    [owner sendEvent:mouse(NSEventTypeLeftMouseDown,point,owner.windowNumber)];
}

// Front to back among this process's windows on screen.
static BOOL above(NSWindow *upper, NSWindow *lower) {
    NSArray *order=[NSWindow windowNumbersWithOptions:0];
    NSUInteger top=[order indexOfObject:@(upper.windowNumber)], bottom=[order indexOfObject:@(lower.windowNumber)];
    return top!=NSNotFound && bottom!=NSNotFound && top<bottom;
}

static NSWindow *titled(NSRect frame) {
    NSWindow *made=[[NSWindow alloc] initWithContentRect:frame
        styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskMiniaturizable
        backing:NSBackingStoreBuffered defer:NO];
    made.releasedWhenClosed=NO;
    return made;
}

// An inactive process has no main window; post what AppKit would.
static void becomeMain(NSWindow *candidate) {
    if (!candidate.mainWindow)
        [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidBecomeMainNotification object:candidate];
}

static void post(NSNotificationName name, id object) {
    [NSNotificationCenter.defaultCenter postNotificationName:name object:object];
}

// Runs AppKit's queue for miniaturizing and window order. Only once the
// launch wait is over, since its timer shares the mode.
static void settle(BOOL (^done)(void)) {
    assert(!waiting);
    NSDate *end=[NSDate dateWithTimeIntervalSinceNow:3];
    while (!done() && end.timeIntervalSinceNow>0) {
        NSEvent *event=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:.05]
            inMode:NSDefaultRunLoopMode dequeue:YES];
        if (event) [NSApp sendEvent:event];
    }
}

// The window server can reorder child windows a moment after their parent.
static BOOL settledAbove(NSWindow *upper, NSWindow *lower) {
    settle(^{ return above(upper,lower); });
    return above(upper,lower);
}

static NSWindow *tabWindow(NSRect frame) {
    NSWindow *made=titled(frame);
    [tabWindows addObject:made];
    return made;
}

static void openNotes(NSWindow *host) {
    [controller show:helpItem];
    assert(window.visible && window.parentWindow==host);
}

static void owe(void) {
    owed=YES;
    testDefaults[lastKey]=@"1.1.0";
}

static BOOL remembered(void) { return !owed && [testDefaults[lastKey] isEqual:@"1.2.0"]; }

static BOOL unseen(void) { return owed && [testDefaults[lastKey] isEqual:@"1.1.0"]; }

static void checkScreen(void) {
    [NSApplication sharedApplication];
    NSWindow *host=tabWindow(NSMakeRect(0,0,320,200));
    [host orderFront:nil];
    quitting=1;
    [waiting fire];
    assert(waiting.valid && !window.visible);
    quitting=0;
    NSWindow *sheet=[[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,200,100)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    [host beginSheet:sheet completionHandler:nil];
    [waiting fire];
    assert(waiting.valid && !window.visible);
    [host endSheet:sheet];
    [sheet orderOut:nil];
    [waiting fire];
    // Shown above the host: the wait ends. Never main, unlike the host.
    assert(!waiting && window.visible && window.parentWindow==host && settledAbove(window,host));
    assert(!window.canBecomeMainWindow && host.canBecomeMainWindow);
    // Being shown, made key, covered or uncovered, or the app becoming
    // active is no sign the notes were seen. Activation asks for the focus.
    post(NSWindowDidBecomeKeyNotification,window);
    post(NSWindowDidChangeOcclusionStateNotification,window);
    focusRequests=0;
    post(NSApplicationDidBecomeActiveNotification,NSApp);
    assert(unseen() && focusRequests==1);
    // Session restore or a tab switch brings the host forward later. The notes
    // used to end up behind it; as its child window they stay on top.
    [host makeKeyAndOrderFront:nil];
    assert(window.visible && settledAbove(window,host) && window.parentWindow==host);
    // Another Figma window comes forward and becomes main: they move above it.
    NSWindow *other=tabWindow(NSMakeRect(40,40,640,420));
    [other makeKeyAndOrderFront:nil];
    becomeMain(other);
    assert(window.visible && settledAbove(window,other) && window.parentWindow==other);
    assert(![host.childWindows containsObject:window]);
    // Tab Memory History is no host: the notes stay with the Figma window.
    NSWindow *history=titled(NSMakeRect(80,80,400,300));
    [history makeKeyAndOrderFront:nil];
    becomeMain(history);
    assert(window.visible && window.parentWindow==other && ![history.childWindows containsObject:window]);
    [history close];
    assert(window.visible && window.parentWindow==other);
    // A sheet hides them, so they neither cover it nor take its focus. While
    // it is open no main window change, Help or activation brings them back.
    [other orderFront:nil];
    [other beginSheet:sheet completionHandler:nil];
    assert(!window.visible && !window.parentWindow);
    becomeMain(host);
    [controller show:helpItem];
    focusRequests=0;
    post(NSApplicationDidBecomeActiveNotification,NSApp);
    assert(!window.visible && !window.parentWindow && !focusRequests);
    [other endSheet:sheet];
    [sheet orderOut:nil];
    assert(window.visible && window.parentWindow==other && settledAbove(window,other));
    NSTextView *body=(NSTextView *)find(window.contentView,@"notes");
    assert([body.string isEqual:@"Changes\n•\tOne"]);
    assert(NSWidth(body.frame)<=body.enclosingScrollView.contentSize.width);
    // Clicks reach the window: mouse events pass the key checks in
    // sendEvent:, and a real click on OK closes the notes and remembers them.
    // Events that start no tracking loop go in directly.
    for (NSNumber *type in @[@(NSEventTypeLeftMouseUp),@(NSEventTypeRightMouseUp),@(NSEventTypeMouseMoved)])
        [window sendEvent:mouse(type.unsignedIntegerValue,NSMakePoint(4,4),window.windowNumber)];
    assert(window.visible && unseen());
    click(find(window.contentView,@"ok"));
    assert(!window.visible && !window.parentWindow && remembered());
    // So do the close button, Escape, Return while the text has focus, and ⌘W.
    void (^closers[])(void)={
        ^{ click([window standardWindowButton:NSWindowCloseButton]); },
        ^{ [window sendEvent:key(@"\033",0,window.windowNumber)]; },
        ^{
            assert([window makeFirstResponder:body] && window.firstResponder==body);
            [window sendEvent:key(@"\r",0,window.windowNumber)];
        },
        ^{ [window performClose:nil]; },
    };
    for (size_t i=0;i<sizeof closers/sizeof closers[0];i++) {
        owe();
        openNotes(other);
        closers[i]();
        assert(!window.visible && !window.parentWindow && remembered());
    }
    // A plain close, as when the app quits, is no sign.
    owe();
    openNotes(other);
    [window close];
    assert(!window.visible && unseen());
    owed=NO;
    testDefaults[lastKey]=@"1.2.0";
    // Closed notes stay closed when another window becomes main.
    becomeMain(host);
    assert(!window.visible && !window.parentWindow);
    // On another display or off screen, the notes move over their new host,
    // and over the same host when Help opens them again.
    openNotes(other);
    [window setFrameOrigin:NSMakePoint(-10000,-10000)];
    [host orderFront:nil];
    becomeMain(host);
    assert(window.parentWindow==host && NSContainsRect(host.screen.frame,window.frame));
    [window setFrameOrigin:NSMakePoint(-10000,-10000)];
    [controller show:helpItem];
    assert(window.parentWindow==host && NSContainsRect(host.screen.frame,window.frame));
    // A closing host hands the notes to the next Figma window. With none left
    // they hide, unseen, and come back above the next one.
    owe();
    [host close];
    assert(window.visible && window.parentWindow==other && settledAbove(window,other));
    [other close];
    assert(!window.visible && !window.parentWindow && wanted && unseen());
    NSWindow *next=tabWindow(NSMakeRect(60,60,500,360));
    [next makeKeyAndOrderFront:nil];
    becomeMain(next);
    assert(window.visible && window.parentWindow==next && settledAbove(window,next));
    // A minimized host hides them, and Help waits; restoring it shows them.
    [next miniaturize:nil];
    settle(^{ return next.miniaturized; });
    assert(next.miniaturized && !window.visible && !window.parentWindow);
    [controller show:helpItem];
    assert(!window.visible);
    [next deminiaturize:nil];
    settle(^{ return (BOOL)!next.miniaturized; });
    assert(window.visible && window.parentWindow==next);
    // Quitting with the notes open remembers nothing: the windows go, and
    // the notes with them, without the person closing them.
    post(NSApplicationWillTerminateNotification,NSApp);
    [next close];
    assert(!window.visible && unseen());
    [window close];
    assert(unseen() && !wanted);
    owed=NO;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        fp_test_exit_quietly();
        useScreen=argc>1 && !strcmp(argv[1],"--screen");
        NSString *dir=[NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
        [NSFileManager.defaultManager createDirectoryAtPath:dir withIntermediateDirectories:YES attributes:nil error:nil];
        writeNote(dir,@"release-notes-1.2.0.md",[@"## Changes\n\n- **One**\n" dataUsingEncoding:NSUTF8StringEncoding]);
        writeNote(dir,@"release-notes-1.3.0.md",[@" \n\n" dataUsingEncoding:NSUTF8StringEncoding]);
        writeNote(dir,@"release-notes-1.5.0.md",repeated(@"- a\n",262144));      // exactly 1 MiB
        writeNote(dir,@"release-notes-1.6.0.md",repeated(@"a",(64<<10)+1));       // one byte over 64 KiB
        writeNote(dir,@"release-notes-1.7.0.md",repeated(@"-\n",2001));           // 2001 lines
        writeNote(dir,@"release-notes-1.8.0.md",repeated(@"- a\n",2000));         // 2000 list items
        writeNote(dir,@"release-notes-1.9.0.md",repeated(@"a",64<<10));           // exactly 64 KiB
        writeNote(dir,@"release-notes-2.0.0.md",[@"---\n\n* * *\n" dataUsingEncoding:NSUTF8StringEncoding]);
        testBundle=[NSBundle bundleWithPath:dir];
        testDefaults=[NSMutableDictionary dictionary];
        tabWindows=[NSHashTable weakObjectsHashTable];

        // Return and keypad Enter confirm; modified Return and Escape do not.
        assert(confirmKey(key(@"\r",0,0)) && confirmKey(key(@"\003",0,0)) && confirmKey(key(@"\r",NSEventModifierFlagShift,0)));
        assert(!confirmKey(key(@"\r",NSEventModifierFlagCommand,0)) && !confirmKey(key(@"\033",0,0)));
        assert(cancelKey(key(@"\033",0,0)) && !cancelKey(key(@"\r",0,0)));
        // Mouse events are neither, and checking them must not raise: reading
        // characters from a click throws, which once dropped every click.
        for (NSNumber *type in @[@(NSEventTypeLeftMouseDown),@(NSEventTypeLeftMouseUp),@(NSEventTypeRightMouseDown),
                                 @(NSEventTypeOtherMouseDown),@(NSEventTypeMouseMoved),@(NSEventTypeLeftMouseDragged)]) {
            NSEvent *event=mouse(type.unsignedIntegerValue,NSZeroPoint,0);
            assert(!confirmKey(event) && !cancelKey(event));
        }

        // Only Figma windows with tabs on screen hold the notes, never Tab
        // Memory History, a minimized or a closing window; the main window
        // first, then the frontmost. Any sheet keeps them away.
        id tab=standIn(YES,YES,NO), second=standIn(YES,YES,NO), history=standIn(YES,NO,NO);
        id minimized=standIn(NO,YES,NO), withSheet=standIn(YES,YES,YES);
        assert(hostable(tab,nil) && !hostable(history,nil) && !hostable(minimized,nil));
        assert(!hostable(tab,tab) && !hostable(nil,nil));
        assert(chooseHost(@[second,tab],tab,nil)==tab);
        assert(chooseHost(@[history,minimized,second,tab],history,nil)==second);
        assert(chooseHost(@[second,tab],second,second)==tab);
        assert(!chooseHost(@[history,minimized],history,nil));
        assert(!sheetOpen(@[tab,history]) && sheetOpen(@[tab,withSheet]));

        // The real window, off screen: out of the ⌘` cycle, and shown with
        // its host in a full screen Space. That it never becomes main shows
        // only on screen, since AppKit makes no hidden window main.
        FPWhatsNewWindow *sample=(FPWhatsNewWindow *)makeWindow(@"- One",@"1.2.0");
        assert(sample.collectionBehavior & NSWindowCollectionBehaviorIgnoresCycle);
        assert(sample.collectionBehavior & NSWindowCollectionBehaviorFullScreenAuxiliary);
        // Mouse and key events go through its sendEvent: without raising.
        assert(checkEvents(sample)==0);
        // Minimize, Zoom and Full Screen act on the host while the notes are
        // key; on their own the notes could do none of them.
        NSMenuItem *minimize=[[NSMenuItem alloc] initWithTitle:@"Minimize" action:@selector(performMiniaturize:)
            keyEquivalent:@"m"];
        assert(![sample validateMenuItem:minimize]);
        RecordingHost *parent=[[RecordingHost alloc] initWithContentRect:NSMakeRect(0,0,320,200)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
        parent.received=[NSMutableArray array];
        [parent addChildWindow:sample ordered:NSWindowAbove];
        assert([sample validateMenuItem:minimize]);
        [sample performMiniaturize:nil];
        [sample performZoom:nil];
        [sample toggleFullScreen:nil];
        assert([parent.received isEqual:(@[@"minimize",@"zoom",@"full screen"])]);
        [parent removeChildWindow:sample];

        // Smoke and probe runs: the menu item only; nothing read or written.
        testDefaults[lastKey]=@"1.1.0";
        NSMenu *help=install(@"1.2.0",YES);
        assert(help.numberOfItems==3 && [help itemAtIndex:0].submenu && [help itemAtIndex:1].separatorItem);
        assert([help indexOfItem:helpItem]==2 && helpItem.enabled && notes);
        assert(!waiting && [testDefaults[lastKey] isEqual:@"1.1.0"]);

        // Not due: remember this version right away. First install without
        // traces of earlier use, unreadable value, same version, downgrade.
        for (id last in @[NSNull.null,@7,@"1.2.0",@"1.3.0"]) {
            if (last==NSNull.null) [testDefaults removeAllObjects];
            else testDefaults[lastKey]=last;
            install(@"1.2.0",NO);
            assert(!waiting && [testDefaults[lastKey] isEqual:@"1.2.0"]);
        }

        // No remembered version but traces of an earlier version: an upgrade.
        [testDefaults removeAllObjects];
        usedBefore=YES;
        install(@"1.2.0",NO);
        assert(waiting.valid && !testDefaults[lastKey]);
        usedBefore=NO;

        // Blank, missing and too large notes count as none: no window, the
        // item is disabled, and the version is remembered. Too large: over
        // 64 KiB, over 2000 lines, or a 1 MiB list.
        for (NSString *current in @[@"1.3.0",@"1.4.0",@"1.5.0",@"1.6.0",@"1.7.0"]) {
            testDefaults[lastKey]=@"1.2.0";
            install(current,NO);
            assert(!notes && !helpItem.enabled && ![controller validateMenuItem:helpItem]);
            assert(!waiting && [testDefaults[lastKey] isEqual:current]);
        }
        // At the limits the notes stay, and 2000 items render.
        for (NSString *current in @[@"1.8.0",@"1.9.0"]) {
            install(current,YES);
            assert(notes && helpItem.enabled);
        }
        install(@"1.8.0",YES);
        NSTimeInterval start=NSProcessInfo.processInfo.systemUptime;
        NSAttributedString *list=fp_render_notes(notes);
        printf("2000 list items rendered in %.3f s\n",NSProcessInfo.processInfo.systemUptime-start);
        assert([list.string hasPrefix:@"•\ta\n"] && [list.string componentsSeparatedByString:@"\n"].count==2000);

        // Notes that render to nothing: nothing shown or remembered, the
        // wait ends and the item is disabled.
        testDefaults[lastKey]=@"1.1.0";
        install(@"2.0.0",NO);
        assert(waiting.valid && notes);
        realPresent=YES;
        NSArray *visible=@[standIn(YES,YES,NO)];
        presentationTick(visible,NO);
        realPresent=NO;
        assert(!waiting && !window && !notes && !helpItem.enabled && [testDefaults[lastKey] isEqual:@"1.1.0"]);

        // Due: wait for a visible main window, without a quit decision, modal
        // or sheet. Remember the version only once shown.
        presented=0;
        testDefaults[lastKey]=@"1.1.0";
        install(@"1.2.0",NO);
        assert(waiting.valid && [testDefaults[lastKey] isEqual:@"1.1.0"]);
        [waiting fire];
        NSArray *ready=@[standIn(YES,YES,NO)];
        for (NSArray *windows in @[@[],@[standIn(NO,YES,NO)],@[standIn(YES,NO,NO)],
                                   @[standIn(YES,YES,NO),standIn(NO,NO,YES)]]) presentationTick(windows,NO);
        presentationTick(ready,YES);
        quitting=1;
        presentationTick(ready,NO);
        quitting=0;
        assert(!presented && waiting.valid && [testDefaults[lastKey] isEqual:@"1.1.0"]);
        if (useScreen) {
            checkScreen();
        } else {
            // The window did not appear: keep waiting, remember nothing.
            shows=NO;
            presentationTick(ready,NO);
            assert(presented==1 && waiting.valid && [testDefaults[lastKey] isEqual:@"1.1.0"]);
            // On screen: the wait ends, and nothing is remembered. Neither do
            // focus, covering windows, activation or quitting.
            shows=YES;
            presentationTick(ready,NO);
            assert(presented==2 && !waiting && owed && [testDefaults[lastKey] isEqual:@"1.1.0"]);
            presentationTick(ready,NO);
            assert(presented==2);
            for (NSNotificationName name in @[NSApplicationDidBecomeActiveNotification,NSWindowDidBecomeKeyNotification,
                                              NSWindowDidChangeOcclusionStateNotification,NSApplicationWillTerminateNotification])
                [NSNotificationCenter.defaultCenter postNotificationName:name object:nil];
            assert(owed && [testDefaults[lastKey] isEqual:@"1.1.0"]);
            // Closed with OK: remembered, once.
            [controller confirm:nil];
            assert(!owed && [testDefaults[lastKey] isEqual:@"1.2.0"]);
            testDefaults[lastKey]=@"1.1.0";
            [controller confirm:nil];
            assert([testDefaults[lastKey] isEqual:@"1.1.0"]);
        }

        // Help opens it before the timer: once it is on screen the timer stops,
        // so it does not open again later. Closing it remembers the version.
        NSWindow *helpHost=nil;
        if (useScreen) {
            helpHost=tabWindow(NSMakeRect(0,0,320,200));
            [helpHost orderFront:nil];
        }
        testDefaults[lastKey]=@"1.1.0";
        install(@"1.2.0",NO);
        NSTimer *timer=waiting;
        presented=0;
        if (!useScreen) {
            shows=NO;
            [controller show:helpItem];
            assert(presented==1 && waiting.valid && [testDefaults[lastKey] isEqual:@"1.1.0"]);
            shows=YES;
            presented=0;
        }
        [controller show:helpItem];
        assert(presented==1 && !waiting && !timer.valid && [testDefaults[lastKey] isEqual:@"1.1.0"]);
        presentationTick(ready,NO);
        assert(presented==1);
        [controller confirm:nil];
        assert(!owed && [testDefaults[lastKey] isEqual:@"1.2.0"]);
        // Without a pending launch presentation, Help only presents.
        testDefaults[lastKey]=@"9.9.9";
        [controller show:helpItem];
        [controller confirm:nil];
        assert(presented==2 && [testDefaults[lastKey] isEqual:@"9.9.9"]);
        [helpHost close];

        [waiting invalidate];
        [NSFileManager.defaultManager removeItemAtPath:dir error:nil];
        puts("What's New launch checks passed");
    }
    return 0;
}
