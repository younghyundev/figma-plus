// rustc --edition 2021 --crate-type staticlib -O tools/quit_fixture.rs -o /tmp/libquit_fixture.a
// clang -fobjc-arc -framework AppKit -framework Security tools/test_update_quit.m /tmp/libquit_fixture.a -o /tmp/test-update-quit
// Runs AppKit's terminate path with the real unsaved.m, self_update.m and the
// Rust quit state machine (src/quit_state.rs). Each case is a child process.
#import <AppKit/AppKit.h>
#import <unistd.h>
#import "test_exit.h"

static NSMutableDictionary *fixtureDefaults;
#define FP_UPDATE_DEFAULTS fixtureDefaults
static NSURL *root;
static NSString *scenario;
static NSURL *path(NSString *name) { return [root URLByAppendingPathComponent:name]; }

@interface NSFileManager (TestTrash)
- (BOOL)testTrash:(NSURL *)url resultingItemURL:(NSURL **)old error:(NSError **)error;
@end
@implementation NSFileManager (TestTrash)
- (BOOL)testTrash:(NSURL *)url resultingItemURL:(NSURL **)old error:(NSError **)error {
    assert([url.path isEqual:path(@"target.app").path]);
    if ([scenario isEqual:@"replace-fails"]) {
        *error=[NSError errorWithDomain:NSCocoaErrorDomain code:NSFileWriteNoPermissionError userInfo:nil];
        return NO;
    }
    *old=path(@"trash.app");
    return [self moveItemAtURL:url toURL:*old error:error];
}
@end

// Keep the real wait-for-exit helper, substituting a recorder for open.
@interface NSTask (Recorder)
- (BOOL)testLaunch:(NSError **)error;
@end
@implementation NSTask (Recorder)
- (BOOL)testLaunch:(NSError **)error {
    NSMutableArray *args=self.arguments.mutableCopy;
    if (args.count>4 && [args[2] isEqual:@"restart"]) {
        assert([args[4] isEqual:path(@"target.app").path]);
        assert([args[1] containsString:@"exec /usr/bin/open"]);
        args[1]=[args[1] stringByReplacingOccurrencesOfString:@"exec /usr/bin/open"
                                                  withString:@"exec /usr/bin/touch \"$2.restart\""];
        self.arguments=args;
    }
    return [self launchAndReturnError:error];
}
@end
#define trashItemAtURL testTrash
#define launchAndReturnError testLaunch
#import "../src/self_update.m"
#undef launchAndReturnError
#undef trashItemAtURL
#import "../src/update_signature.m"
static int commits, exits;
static void countedExit(int replace) {
    exits++;
    commits+=replace;
    fp_exit_install(replace);
}
#define fp_exit_install countedExit
#import "../src/unsaved.m"
#undef fp_exit_install

// From tools/quit_fixture.rs, around the real decision functions.
int fixture_starts(void);
int fixture_begin(int native);
int fixture_decide(int allow);
int fixture_recover(void);

@implementation FPAlert
- (NSButton *)dismissButtonForEvent:(NSEvent *)event { return nil; }
- (NSButton *)smokeEscape { return nil; }
@end
int fp_korean(void) { return 0; }

static void later(double seconds, void (^block)(void)) {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW,(int64_t)(seconds*NSEC_PER_SEC)),dispatch_get_main_queue(),block);
}

// The main queue also runs inside AppKit's NSTerminateLater loop, like the
// window checks that start_quit waits for.
static void decideWhenStarted(int allow) {
    if (fixture_starts()) {
        assert(fixture_decide(allow)==0);
        return;
    }
    later(0.01,^{ decideWhenStarted(allow); });
}

static void stage(void) {
    preparing=[FPPreparation new];
    preparing.stage=path(@"stage/new.app");
    completePreparation(preparing,path(@"target.app"),nil,^(NSString *error){ assert(0); });
    assert(pending && destination);
}

static void finishKept(void) {
    assert(!fp_install_pending() && !pending && !destination && !fp_quit_in_progress());
    assert([fm fileExistsAtPath:path(@"target.app/old").path] && ![fm fileExistsAtPath:path(@"target.app/new").path]);
    exit(0);
}

// Tauri's check is running when Cmd-Q arrives. The check finishes before the
// fp_begin_quit that applicationShouldTerminate: queued.
static void race(int allow) {
    stage();
    assert(fixture_begin(0));
    [NSTimer scheduledTimerWithTimeInterval:0.05 repeats:NO block:^(__unused NSTimer *timer){
        dispatch_async(dispatch_get_main_queue(),^{ assert(fixture_decide(allow)==0); });
        [NSApp terminate:nil];
        assert(!allow);
        later(0.2,^{
            assert(fixture_starts()==0);
            finishKept();
        });
    }];
}

@interface TestDelegate : NSObject <NSApplicationDelegate>
@end
@implementation TestDelegate
- (void)applicationDidFinishLaunching:(NSNotification *)note {
    assert(fp_install_quit());
    dispatch_async(dispatch_get_main_queue(),^{
        if ([scenario isEqual:@"native-no"] || [scenario isEqual:@"native-yes"]) {
            // The install timer calls terminate:, as after Install and Restart.
            int allow=[scenario isEqual:@"native-yes"];
            stage();
            decideWhenStarted(allow);
            later(0.5,^{
                assert(!allow && fixture_starts()==1);
                finishKept();
            });
        } else if ([scenario isEqual:@"race-yes"]) {
            race(1);
        } else if ([scenario isEqual:@"race-no"]) {
            race(0);
        } else if ([scenario isEqual:@"survive"]) {
            // app.exit(0) was approved but the event loop kept running.
            stage();
            assert(fixture_begin(0));
            later(0.05,^{
                assert(fixture_decide(1)==1 && fp_quit_in_progress() && pending);
                assert([fm fileExistsAtPath:path(@"target.app/old").path]);
                later(0.1,^{
                    assert(fixture_recover()==1 && !commits);
                    finishKept();
                });
            });
        } else if ([scenario isEqual:@"exit-pending"]) {
            // The last window closed before the install timer fired: Tauri's
            // RunEvent::Exit commits, then Tao calls process::exit.
            stage();
            fp_commit_exit(1);
            assert(commits==1 && !pending);
            exit(0);
        } else if ([scenario isEqual:@"exit-without-event"]) {
            // No C exit handler replaces the app behind AppKit's back.
            stage();
            exit(0);
        } else if ([scenario isEqual:@"abnormal"]) {
            // app.exit with a nonzero code only cleans up.
            stage();
            fp_commit_exit(0);
            assert(!commits && !pending);
            exit(0);
        } else if ([scenario isEqual:@"replace-fails"]) {
            // No dialog at exit. The failure is kept for the next launch and
            // the old app is not restarted.
            stage();
            fp_commit_exit(1);
            assert(commits==1 && !pending && [fixtureDefaults[@"FPUpdateInstallFailure"] length]);
            assert([fp_take_install_failure() length] && !fixtureDefaults.count && !fp_take_install_failure());
            exit(0);
        } else if ([scenario isEqual:@"exit-preparing"] || [scenario isEqual:@"abnormal-preparing"]) {
            // An abnormal exit code cleans up a preparation just the same.
            int replace=[scenario isEqual:@"exit-preparing"];
            FPPreparation *job=[FPPreparation new];
            job.work=path(@"work");
            job.stage=path(@"stage/new.app");
            assert([fm createDirectoryAtURL:job.work withIntermediateDirectories:NO attributes:nil error:nil]);
            preparing=job;
            dispatch_group_async(job.worker,dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0),^{
                runPreparation(job,^NSString *{
                    while (!job.cancelled) usleep(1000);
                    return nil;
                });
            });
            later(0.05,^{
                fp_commit_exit(replace);
                assert(exits==1 && commits==replace);
                exit(0);
            });
        } else {
            assert(0);
        }
    });
}
@end

// Registered before fp_install_quit, so it runs after the commit handler.
static void checkCommits(void) {
    if (commits>1 || exits>1) _exit(3);
}

static void check(NSString *binary, NSString *name, BOOL installed, BOOL staged) {
    root=[NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString]];
    for (NSString *dir in @[@"target.app/old",@"stage/new.app/new"])
        assert([fm createDirectoryAtURL:path(dir) withIntermediateDirectories:YES attributes:nil error:nil]);
    NSTask *child=[NSTask new];
    child.executableURL=[NSURL fileURLWithPath:binary];
    child.arguments=@[root.path,name];
    assert([child launchAndReturnError:nil]);
    [child waitUntilExit];
    if (child.terminationStatus!=0) {
        fprintf(stderr,"%s: child exited with %d\n",name.UTF8String,child.terminationStatus);
        exit(1);
    }
    assert([fm fileExistsAtPath:path(@"stage").path]==staged && ![fm fileExistsAtPath:path(@"work").path]);
    assert([fm fileExistsAtPath:path(installed ? @"target.app/new" : @"target.app/old").path]);
    assert([fm fileExistsAtPath:path(@"trash.app/old").path]==installed);
    NSString *marker=path(@"target.app.restart").path;
    // The helper waits for the child to exit. Give an unwanted restart time to show.
    for (int i=0;i<(installed ? 100 : 20) && ![fm fileExistsAtPath:marker];i++) usleep(50000);
    assert([fm fileExistsAtPath:marker]==installed);
    assert([fm removeItemAtURL:root error:nil]);
    printf("%s ok\n",name.UTF8String);
}

int main(int argc,char **argv) {
    @autoreleasepool {
        fp_test_exit_quietly();
        if (argc==1) {
            NSDictionary<NSString *,NSNumber *> *cases=@{
                @"native-no":@NO, @"native-yes":@YES, @"race-no":@NO, @"race-yes":@YES,
                @"survive":@NO, @"exit-pending":@YES, @"exit-preparing":@NO,
                @"abnormal":@NO, @"abnormal-preparing":@NO, @"replace-fails":@NO,
            };
            for (NSString *name in [cases.allKeys sortedArrayUsingSelector:@selector(compare:)])
                check(@(argv[0]),name,cases[name].boolValue,NO);
            // Without RunEvent::Exit or WillTerminate nothing is installed or
            // removed; the staged copy is left for the temporary folder.
            check(@(argv[0]),@"exit-without-event",NO,YES);
            puts("OK");
            return 0;
        }
        alarm(8);
        fixtureDefaults=[NSMutableDictionary dictionary];
        root=[NSURL fileURLWithPath:@(argv[1])];
        scenario=@(argv[2]);
        atexit(checkCommits);
        [NSApplication sharedApplication];
        static TestDelegate *delegate;
        delegate=[TestDelegate new];
        NSApp.delegate=delegate;
        [NSApp run];
        return 1;
    }
}
