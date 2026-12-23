// clang -fobjc-arc -Wall -Werror -framework AppKit -framework WebKit tools/test_alert_keys.m -o /tmp/test-alert-keys
// FPAlert dismisses on a plain Escape alone. Every other event passes through
// untouched and without raising: reading characters from a mouse event throws.
#import "../src/controls.m"
#import "test_exit.h"

// What controls.m links from Rust and the other sources; unused here.
int fp_scale(int value, int delta) { return value+delta; }
int fp_plan_reload(void) { return 0; }
int fp_next_reload(void) { return 0; }
void fp_install_updates(const char *version, BOOL testing) {}
void fp_install_whats_new(NSMenu *help, const char *version, BOOL testing) {}
int fp_smoke_whats_new(void) { return 0; }
int fp_smoke_updates(void) { return 0; }

static NSEvent *key(NSEventType type, NSString *character, NSEventModifierFlags flags) {
    return [NSEvent keyEventWithType:type location:NSZeroPoint modifierFlags:flags timestamp:0 windowNumber:0
        context:nil characters:character charactersIgnoringModifiers:character isARepeat:NO
        keyCode:[character isEqual:@"\033"] ? 53 : 36];
}

int main(void) {
    @autoreleasepool {
        fp_test_exit_quietly();
        [NSApplication sharedApplication];
        FPAlert *alert=reloadAlert();
        NSButton *cancel=alert.buttons[alert.dismissIndex];
        assert([alert dismissButtonForEvent:key(NSEventTypeKeyDown,@"\033",0)]==cancel && [alert smokeEscape]==cancel);
        assert(![alert dismissButtonForEvent:key(NSEventTypeKeyDown,@"\033",NSEventModifierFlagCommand)]);
        assert(![alert dismissButtonForEvent:key(NSEventTypeKeyDown,@"\033",NSEventModifierFlagControl)]);
        assert(![alert dismissButtonForEvent:key(NSEventTypeKeyDown,@"\r",0)]);
        for (NSNumber *type in @[@(NSEventTypeLeftMouseDown),@(NSEventTypeLeftMouseUp),@(NSEventTypeRightMouseDown),
                                 @(NSEventTypeOtherMouseDown),@(NSEventTypeMouseMoved),@(NSEventTypeLeftMouseDragged)]) {
            NSEvent *click=[NSEvent mouseEventWithType:type.unsignedIntegerValue location:NSZeroPoint modifierFlags:0
                timestamp:0 windowNumber:0 context:nil eventNumber:0 clickCount:1 pressure:1];
            assert(![alert dismissButtonForEvent:click]);
        }
        // Releasing Escape dismisses nothing; pressing it did.
        assert(![alert dismissButtonForEvent:key(NSEventTypeKeyUp,@"\033",0)]);
        puts("FPAlert key checks passed");
    }
    return 0;
}
