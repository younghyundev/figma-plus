// clang -fobjc-arc -framework AppKit tools/test_update_quit.m -o /tmp/test-update-quit
#import <AppKit/AppKit.h>
#import <assert.h>
#import <unistd.h>

static NSURL *root;
static NSURL *path(NSString *name) { return [root URLByAppendingPathComponent:name]; }

@interface NSFileManager (TestTrash)
- (BOOL)testTrash:(NSURL *)url resultingItemURL:(NSURL **)old error:(NSError **)error;
@end
@implementation NSFileManager (TestTrash)
- (BOOL)testTrash:(NSURL *)url resultingItemURL:(NSURL **)old error:(NSError **)error {
    assert([url.path isEqual:path(@"target.app").path]);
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
    assert([args[2] isEqual:@"restart"] && [args[4] isEqual:path(@"target.app").path]);
    assert([args[1] containsString:@"exec /usr/bin/open"]);
    args[1]=[args[1] stringByReplacingOccurrencesOfString:@"exec /usr/bin/open"
                                              withString:@"exec /usr/bin/touch \"$2.restart\""];
    self.arguments=args;
    return [self launchAndReturnError:error];
}
@end
#define trashItemAtURL testTrash
#define launchAndReturnError testLaunch
#import "../src/self_update.m"
#undef launchAndReturnError
#undef trashItemAtURL
static int commits;
static void countedFinish(int value) {
    commits+=value;
    fp_finish_install(value);
}
#define fp_finish_install countedFinish
#import "../src/unsaved.m"
#undef fp_finish_install

@implementation FPAlert
- (NSButton *)dismissButtonForEvent:(NSEvent *)event { return nil; }
- (NSButton *)smokeEscape { return nil; }
@end
static BOOL allow, replied, overlap, quitting;
int fp_quit_in_progress(void) { return quitting; }
int fp_quit_approved(void) { return 0; }
int fp_korean(void) { return 0; }
void fp_begin_quit(void) {
    assert(pending && !replied);
    replied=YES;
    fp_reply_quit(allow);
    if (!allow) dispatch_async(dispatch_get_main_queue(),^{
        assert(!fp_install_pending() && !destination);
        exit(0);
    });
}

@interface TestDelegate : NSObject <NSApplicationDelegate>
@end
@implementation TestDelegate
- (void)applicationDidFinishLaunching:(NSNotification *)note {
    assert(fp_install_quit());
    dispatch_async(dispatch_get_main_queue(),^{
        preparing=[FPPreparation new];
        preparing.stage=path(@"stage/new.app");
        completePreparation(preparing,path(@"target.app"),nil,^(NSString *error){ assert(0); });
        if (overlap) {
            quitting=YES;
            [NSTimer scheduledTimerWithTimeInterval:0.05 repeats:NO block:^(__unused NSTimer *timer){
                assert(!replied && pending);
                fp_finish_exit(1);
                assert(commits==1 && !pending);
                [NSNotificationCenter.defaultCenter postNotificationName:NSApplicationWillTerminateNotification object:NSApp];
                assert(commits==1);
                exit(0);
            }];
        }
    });
}
@end

static void check(NSString *binary, BOOL approve, BOOL race) {
    root=[NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString]];
    for (NSString *name in @[@"target.app/old",@"stage/new.app/new"])
        assert([fm createDirectoryAtURL:path(name) withIntermediateDirectories:YES attributes:nil error:nil]);
    NSTask *child=[NSTask new];
    child.executableURL=[NSURL fileURLWithPath:binary];
    child.arguments=@[root.path,race ? @"race" : approve ? @"yes" : @"no"];
    assert([child launchAndReturnError:nil]);
    [child waitUntilExit];
    assert(child.terminationStatus==0);
    assert(![fm fileExistsAtPath:path(@"stage").path]);
    assert([fm fileExistsAtPath:path(approve ? @"target.app/new" : @"target.app/old").path]);
    assert([fm fileExistsAtPath:path(@"trash.app/old").path]==approve);
    NSString *marker=path(@"target.app.restart").path;
    for (int i=0;approve && i<100 && ![fm fileExistsAtPath:marker];i++) usleep(50000);
    assert([fm fileExistsAtPath:marker]==approve);
    assert([fm removeItemAtURL:root error:nil]);
}

int main(int argc,char **argv) {
    @autoreleasepool {
        if (argc==1) {
            check(@(argv[0]),NO,NO);
            check(@(argv[0]),YES,NO);
            check(@(argv[0]),YES,YES);
            puts("OK");
            return 0;
        }
        alarm(8);
        root=[NSURL fileURLWithPath:@(argv[1])];
        overlap=[@(argv[2]) isEqual:@"race"];
        allow=[@(argv[2]) isEqual:@"yes"];
        [NSApplication sharedApplication];
        static TestDelegate *delegate;
        delegate=[TestDelegate new];
        NSApp.delegate=delegate;
        [NSApp run];
        return 1;
    }
}
