// clang -fobjc-arc -framework AppKit -framework UniformTypeIdentifiers tools/test_update_ui.m -o /tmp/test-update-ui
#import "../src/alerts.h"
#import "../src/self_update.h"
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <assert.h>

static int alerts, searches, feeds, offers, downloads;
static NSData *feed;
static BOOL installing;
static void (^duringProgress)(void), (^duringOffer)(void);
static int prepared, questions;
static void (^complete)(NSURL *);

// Capture progress messages without initializing NSApplication.
@interface TestAlert : NSObject
@property(copy) NSString *messageText, *informativeText;
- (NSInteger)runModal;
@end
@implementation TestAlert
- (NSInteger)runModal {
    assert(self.informativeText.length);
    alerts++;
    if (duringProgress) duringProgress();
    return NSAlertFirstButtonReturn;
}
@end
#define NSAlert TestAlert
#import "../src/update.m"
#undef NSAlert

@implementation FPAlert
- (NSInteger)runModal {
    questions++;
    void (^change)(void)=duringOffer;
    duringOffer=nil;
    if (change) change();
    return NSAlertFirstButtonReturn;
}
- (NSButton *)dismissButtonForEvent:(NSEvent *)event { return nil; }
- (NSButton *)smokeEscape { return nil; }
@end
@implementation FPStripButton
@end
void fp_reload_all(void) { assert(0); }
void fp_install_notifications(NSMenu *menu, BOOL isolated) {}
BOOL fp_notifications_smoke(NSMenu *menu) { return NO; }
void fp_clean_updates(NSString *installed) { assert(0); }
void fp_fetch_feed(void (^done)(NSData *,NSString *)) { feeds++; done(feed,nil); }
void fp_show_copies(NSAlert *alert) { }
void fp_stop_watch(void) {}
NSString *fp_update_text(NSString *en, NSString *ko) { return en; }
NSString *fp_install_progress(void) { return @"busy"; }
BOOL fp_install_pending(void) { return installing; }
NSString *fp_install_location_error(void) { return nil; }
void fp_prepare_install(NSURL *image, NSDictionary *release, void (^failure)(NSString *)) { assert(image==cached && release==available); prepared++; }
void fp_find_image(NSDictionary *release, BOOL watch, void (^found)(NSURL *)) { searches++; }
int fp_compare_release(const char *a,const char *b,const char *link) { return 1; }
BOOL fp_valid_hash(id value) { return YES; }
BOOL fp_valid_dmg(id link,NSString *version) { return YES; }
void fp_fetch_image(NSDictionary *release, void (^done)(NSURL *)) { downloads++; complete=[done copy]; }

@interface ManualUpdates : FPUpdates
@end
@implementation ManualUpdates
+ (void)offer:(NSURL *)image release:(NSDictionary *)release {
    assert(image==cached && image && release==available);
    assert(!showingProgress);
    offers++;
}
@end

int main(void) {
    @autoreleasepool {
        current=@"1.0.0";
        NSData *data=[NSJSONSerialization dataWithJSONObject:@{@"version":@"2.0.0",
            @"url":@"https://example.invalid/",@"sha256":@"hash",@"dmg":@"image"} options:0 error:nil];
        [FPUpdates finish:data error:nil manual:NO];
        assert(!available && downloading && !alerts);
        [FPUpdates show:nil];
        assert(alerts==1);
        complete(nil);
        assert(available && !cached && !downloading && alerts==1);
        [FPUpdates show:nil];
        assert(searches==1);
        [ManualUpdates finish:data error:nil manual:YES];
        assert(!available && downloading && alerts==1);
        NSURL *file=[NSURL fileURLWithPath:@"/tmp/fixture.dmg"];
        complete(file);
        assert(available && cached==file && !downloading && alerts==1);
        assert(offers==1);
        offers=0;
        installing=YES;
        [FPUpdates show:nil];
        assert(alerts==2);
        [FPUpdates offer:file release:available];
        assert(alerts==3 && searches==1);
        installing=NO;
        checkItem=(NSMenuItem *)[NSObject new];
        feed=data;
        [ManualUpdates check:checkItem];
        assert(feeds==1 && offers==1 && downloads==2 && cached==file);
        NSMutableDictionary *next=available.mutableCopy;
        next[@"version"]=@"3.0.0";
        feed=[NSJSONSerialization dataWithJSONObject:next options:0 error:nil];
        [ManualUpdates check:checkItem];
        assert(feeds==2 && offers==1 && downloads==3 && downloading && !cached);
        complete(file);
        assert([available[@"version"] isEqual:@"3.0.0"]);
        next[@"sha256"]=@"changed";
        feed=[NSJSONSerialization dataWithJSONObject:next options:0 error:nil];
        [ManualUpdates check:checkItem];
        assert(feeds==3 && offers==2 && downloads==4 && downloading && !cached);
        duringProgress=^{
            complete(file);
            assert(offers==2);
        };
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.7]];
        assert(offers==3 && alerts==4);
        duringProgress=nil;
        [NSApplication sharedApplication];
        duringOffer=^{
            [FPUpdates finish:data error:nil manual:NO];
        };
        [FPUpdates show:nil];
        assert(!prepared && downloading && alerts==5);
        complete(file);
        duringOffer=^{
            [FPUpdates finish:feed error:nil manual:NO];
            complete([NSURL fileURLWithPath:@"/tmp/new.dmg"]);
        };
        [FPUpdates show:nil];
        assert(prepared==1 && questions==3);
        [ManualUpdates finish:data error:nil manual:YES];
        complete(nil);
        assert(searches==2 && !cached);
        puts("OK");
    }
}
