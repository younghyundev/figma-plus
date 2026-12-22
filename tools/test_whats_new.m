// rustc --edition 2021 --crate-type staticlib -O tools/whats_new_fixture.rs -o /tmp/libwhats_new_fixture.a
// clang -fobjc-arc -Wall -Werror -framework AppKit tools/test_whats_new.m /tmp/libwhats_new_fixture.a -o /tmp/test-whats-new
// Checks when What's New is scheduled, shown and remembered, with the real
// Rust decision and no screen: stand-in windows and a counted presentation
// whose outcome the test chooses. Pass --screen to also open the real window
// over a visible one and press Return and Escape, as test_strip.m does.
#import <AppKit/AppKit.h>
#import <assert.h>

static NSMutableDictionary *testDefaults;
static NSBundle *testBundle;
static BOOL usedBefore;
static int presented;
static BOOL useScreen, realPresent, shows=YES;
static BOOL present(void);
static BOOL countPresent(void) {
    presented++;
    return useScreen || realPresent ? present() : shows;
}
#define FP_WHATS_NEW_DEFAULTS testDefaults
#define FP_WHATS_NEW_BUNDLE testBundle
#define FP_WHATS_NEW_PRESENT countPresent
#define FP_WHATS_NEW_USED_BEFORE usedBefore

static int quitting;
int fp_quit_in_progress(void) { return quitting; }

#import "../src/whats_new.m"

// Answers what readyToPresent asks of a window.
@interface StandInWindow : NSObject
@property(getter=isVisible) BOOL visible;
@property BOOL main;
@property(strong) id attachedSheet;
@end
@implementation StandInWindow
- (BOOL)canBecomeMainWindow { return self.main; }
@end

static StandInWindow *standIn(BOOL visible, BOOL main, BOOL sheet) {
    StandInWindow *w=[StandInWindow new];
    w.visible=visible;
    w.main=main;
    w.attachedSheet=sheet ? [NSObject new] : nil;
    return w;
}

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

static void checkScreen(void) {
    [NSApplication sharedApplication];
    NSWindow *host=[[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,320,200)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    host.releasedWhenClosed=NO;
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
    assert(!waiting && window.visible && [testDefaults[lastKey] isEqual:@"1.2.0"]);
    NSTextView *body=(NSTextView *)find(window.contentView,@"notes");
    assert([body.string isEqual:@"Changes\n•\tOne"]);
    assert(NSWidth(body.frame)<=body.enclosingScrollView.contentSize.width);
    // Return presses OK while the notes text has focus.
    assert([window makeFirstResponder:body] && window.firstResponder==body);
    [window sendEvent:key(@"\r",0,window.windowNumber)];
    assert(!window.visible);
    [controller show:helpItem];
    assert(window.visible);
    [window sendEvent:key(@"\033",0,window.windowNumber)];
    assert(!window.visible);
    [controller show:helpItem];
    [controller confirm:nil];
    assert(!window.visible);
    [host close];
}

int main(int argc, char **argv) {
    @autoreleasepool {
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

        // Return and keypad Enter confirm; modified Return and Escape do not.
        assert(confirmKey(key(@"\r",0,0)) && confirmKey(key(@"\003",0,0)) && confirmKey(key(@"\r",NSEventModifierFlagShift,0)));
        assert(!confirmKey(key(@"\r",NSEventModifierFlagCommand,0)) && !confirmKey(key(@"\033",0,0)));
        assert(cancelKey(key(@"\033",0,0)) && !cancelKey(key(@"\r",0,0)));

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
            shows=YES;
            presentationTick(ready,NO);
            assert(presented==2 && !waiting && [testDefaults[lastKey] isEqual:@"1.2.0"]);
            presentationTick(ready,NO);
            assert(presented==2);
        }

        // Help opens it before the timer: once it is on screen the timer stops
        // and the version is remembered, so it does not open again later.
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
        assert(presented==1 && !waiting && !timer.valid && [testDefaults[lastKey] isEqual:@"1.2.0"]);
        presentationTick(ready,NO);
        assert(presented==1);
        // Without a pending launch presentation, Help only presents.
        testDefaults[lastKey]=@"9.9.9";
        [controller show:helpItem];
        assert(presented==2 && [testDefaults[lastKey] isEqual:@"9.9.9"]);

        [waiting invalidate];
        [NSFileManager.defaultManager removeItemAtPath:dir error:nil];
        puts("What's New launch checks passed");
    }
    return 0;
}
