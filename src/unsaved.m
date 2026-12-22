#import "alerts.h"
#import "self_update.h"
#import <objc/runtime.h>

extern int fp_korean(void);
extern int fp_request_quit(void);
extern void fp_begin_quit(void);

static NSApplicationTerminateReply shouldTerminate(__unused id delegate, __unused SEL selector,
                                                   __unused NSApplication *app) {
    // Record the outstanding reply now. A decision that finishes before the
    // queued start must still answer, or AppKit waits forever.
    if (fp_request_quit()) return NSTerminateNow;
    dispatch_async(dispatch_get_main_queue(), ^{ fp_begin_quit(); });
    return NSTerminateLater;
}

// The only place that replaces the app with a staged update, or cleans up a
// preparation, at exit. Tauri's RunEvent::Exit calls it after the event loop
// ends and before Tao calls process::exit, including after the last window
// closes; AppKit's WillTerminate covers terminate:. Both run on the main
// thread before exit(), so no C exit handler is needed. replace=0 (an
// abnormal exit code) cleans up the same way but never replaces the app.
void fp_commit_exit(int replace) {
    static BOOL committed;
    if (committed || !NSThread.isMainThread) return;
    committed = YES;
    @autoreleasepool {
        fp_exit_install(replace);
    }
}

// Tao only implements applicationWillTerminate. Dock Quit can bypass ExitRequested.
int fp_install_quit(void) {
    [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationWillTerminateNotification
        object:NSApp queue:nil usingBlock:^(__unused NSNotification *note){ fp_commit_exit(1); }];
    return class_addMethod(object_getClass(NSApp.delegate), @selector(applicationShouldTerminate:),
                           (IMP)shouldTerminate, "Q@:@");
}

void fp_reply_quit(int allow) {
    if (!allow) fp_cancel_install();
    [NSApp replyToApplicationShouldTerminate:allow != 0];
}

NSAlert *fp_warning(int kind) {
    BOOL ko = fp_korean();
    NSArray *titles = ko ? @[@"저장되지 않은 변경 사항이 있는 탭을 닫으시겠습니까?",
                             @"저장되지 않은 변경 사항을 삭제하시겠습니까?",
                             @"저장되지 않은 변경 사항이 있는 탭을 다시 로드하시겠습니까?"]
                         : @[@"Close tab with unsaved changes?", @"Discard unsaved changes?",
                             @"Reload tab with unsaved changes?"];
    NSArray *details = ko ? @[@"변경 사항이 저장되게 하려면 Figma가 다시 연결될 때까지 이 탭을 열어 두세요.",
                              @"현재 변경 사항을 저장하고 있습니다. 지금 창을 닫으면 변경 사항이 손실됩니다.",
                              @"변경 사항이 저장되게 하려면 이 탭을 다시 로드하지 말고 Figma가 다시 연결될 때까지 기다리세요."]
                          : @[@"To make sure your changes are saved, keep this tab open until Figma reconnects.",
                              @"Changes are currently being saved. Your changes will be lost if you close the window now.",
                              @"To make sure your changes are saved, wait until Figma reconnects before reloading this tab."];
    NSArray *actions = ko ? @[@"탭 닫기", @"창 닫기 및 변경 사항 삭제", @"탭 새로 고침"]
                          : @[@"Close Tab", @"Close Window & Discard Changes", @"Reload Tab"];
    FPAlert *alert = [FPAlert new];
    alert.dismissIndex = 1;
    alert.alertStyle = NSAlertStyleWarning;
    alert.messageText = titles[kind];
    alert.informativeText = details[kind];
    NSButton *action = [alert addButtonWithTitle:actions[kind]];
    NSButton *cancel = [alert addButtonWithTitle:ko ? @"취소" : @"Cancel"];
    alert.window.defaultButtonCell = cancel.cell;
    action.keyEquivalent = @"";
    cancel.keyEquivalent = @"\r";
    return alert;
}

int fp_unsaved_warning(int kind) {
    return [fp_warning(kind) runModal] == NSAlertFirstButtonReturn;
}
