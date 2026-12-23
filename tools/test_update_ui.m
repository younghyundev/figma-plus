// clang -fobjc-arc -framework AppKit -framework Security -framework UniformTypeIdentifiers tools/test_update_ui.m -o /tmp/test-update-ui
#import <Foundation/Foundation.h>
static NSMutableDictionary *testDefaults;
#define FP_UPDATE_DEFAULTS testDefaults
#import "../src/alerts.h"
#import "../src/self_update.h"
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import "test_exit.h"

static int alerts, searches, watches, feeds, offers, downloads, stops;
static NSData *feed;
static NSString *feedTag;
static BOOL installing, trusted=YES, quitting, holdFeed;
static void (^feedDone)(NSData *,NSString *,NSString *);
static void (^duringProgress)(void), (^duringOffer)(void);
static int prepared, questions;
static NSInteger lastButtons;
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

// The tag latest/download/latest.json redirects to, as the real feed reports it.
static NSString *tagOf(NSData *data) {
    return [NSJSONSerialization JSONObjectWithData:data options:0 error:nil][@"version"];
}

@implementation FPAlert
- (NSInteger)runModal {
    questions++;
    lastButtons=self.buttons.count;
    void (^change)(void)=duringOffer;
    duringOffer=nil;
    if (change) change();
    // Accept installs. The manual download dialog answers "Not now" so no browser opens.
    return [self.messageText isEqual:@"Install and Restart"] ? NSAlertFirstButtonReturn : NSAlertSecondButtonReturn;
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
void fp_fetch_feed(void (^done)(NSData *,NSString *,NSString *)) {
    feeds++;
    if (holdFeed) feedDone=[done copy];
    else done(feed,feedTag ?: tagOf(feed),nil);
}
int fp_quit_in_progress(void) { return quitting; }
void fp_show_copies(NSAlert *alert) { }
void fp_stop_watch(void) { stops++; }
NSString *fp_update_text(NSString *en, NSString *ko) { return en; }
NSString *fp_install_progress(void) { return @"busy"; }
BOOL fp_install_pending(void) { return installing; }
NSString *fp_install_location_error(void) { return nil; }
static NSURL *installed;
void fp_prepare_install(NSURL *image, NSDictionary *release, void (^failure)(NSString *)) { assert(release==available); installed=image; prepared++; }
NSString *fp_take_install_failure(void) { return nil; }
void fp_find_image(NSDictionary *release, BOOL watch, void (^found)(NSURL *)) { searches++; watches+=watch; }
int fp_compare_release(const char *a,const char *b,const char *link) { return 1; }
// Real signatures are covered by test_self_update.m and the Rust feed tests.
BOOL fp_release_signed(NSDictionary *release) { return trusted; }
BOOL fp_release_signed_by(NSDictionary *release, NSArray<NSData *> *keys) { return trusted; }
NSData *fp_release_message(NSDictionary *release) { return nil; }
BOOL fp_update_keys_ok(void) { return YES; }
void fp_fetch_image(NSDictionary *release, void (^done)(NSURL *)) { downloads++; complete=[done copy]; }

@interface ManualUpdates : FPUpdates
@end
static NSURL *offered;
@implementation ManualUpdates
+ (void)offer:(NSURL *)image release:(NSDictionary *)release {
    assert(image && release==available);
    offered=image;
    assert(!showingProgress);
    offers++;
}
@end

// Feeds name their own tag page, as parse() requires.
static NSData *json(NSDictionary *release) {
    NSMutableDictionary *copy=release.mutableCopy;
    copy[@"url"]=[NSString stringWithFormat:@"https://github.com/younghyundev/figma-plus/releases/tag/v%@",copy[@"version"]];
    return [NSJSONSerialization dataWithJSONObject:copy options:0 error:nil];
}

int main(void) {
    @autoreleasepool {
        fp_test_exit_quietly();
        current=@"1.0.0";
        testDefaults=[NSMutableDictionary dictionary];
        NSMutableDictionary *base=[@{@"version":@"2.0.0",
            @"sha256":@"hash",@"dmg":@"image",@"signature":@"sig"} mutableCopy];
        NSData *data=json(base);
        NSURL *file=[NSURL fileURLWithPath:@"/tmp/fixture.dmg"];

        // A new release stays hidden until its DMG is downloaded and verified.
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        assert(!available && downloading && !alerts && downloads==1);
        [FPUpdates show:nil];
        assert(alerts==1);
        complete(nil);
        assert(available && !cached && !downloading && alerts==1);
        [FPUpdates show:nil];
        assert(searches==1 && !watches);

        // Checking the same release again keeps the button and the Downloads
        // watch for that version, even when the download fails again.
        int before=stops;
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        assert(available && downloading && downloads==2 && stops==before);
        complete(nil);
        assert(available && !cached && stops==before);

        // A manual check offers the verified download directly.
        [ManualUpdates finish:data tag:tagOf(data) error:nil manual:YES];
        assert(available && downloading && downloads==3 && alerts==1);
        complete(file);
        assert(available && cached==file && !downloading && alerts==1);
        assert(offers==1);

        // The button checks the remembered file and checksum before offering
        // it, and falls back to the Downloads search if it is gone.
        [ManualUpdates show:nil];
        assert(downloads==4 && downloading && offers==1 && available);
        complete(file);
        assert(offers==2 && cached==file);
        [ManualUpdates show:nil];
        assert(downloads==5);
        complete(nil);
        assert(offers==2 && !cached && searches==2 && available);
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        complete(file);
        assert(cached==file && downloads==6);

        offers=0;
        installing=YES;
        [FPUpdates show:nil];
        assert(alerts==2);
        [FPUpdates offer:file release:available];
        assert(alerts==3 && searches==2);
        installing=NO;
        checkItem=(NSMenuItem *)[NSObject new];
        feed=data;
        [ManualUpdates check:checkItem];
        assert(feeds==1 && downloads==7);
        complete(file);
        assert(offers==1 && cached==file);

        // A new version replaces the button and stops the old watch.
        NSMutableDictionary *next=available.mutableCopy;
        next[@"version"]=@"3.0.0";
        feed=json(next);
        before=stops;
        [ManualUpdates check:checkItem];
        assert(feeds==2 && offers==1 && downloads==8 && downloading && !cached && !available && stops==before+1);
        complete(file);
        assert([available[@"version"] isEqual:@"3.0.0"]);
        next[@"sha256"]=@"changed";
        feed=json(next);
        [ManualUpdates check:checkItem];
        assert(feeds==3 && offers==2 && downloads==9 && downloading && !cached);
        duringProgress=^{
            complete(file);
            assert(offers==2);
        };
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.7]];
        assert(offers==3 && alerts==4);
        duringProgress=nil;

        // After a signed 3.0.0, an older signed feed is a replay and is
        // ignored. So is a feed whose JSON version differs from its tag.
        assert([testDefaults[@"FPUpdateHighestSignedVersion"] isEqual:@"3.0.0"]);
        NSDictionary *seen=available;
        int fetches=downloads;
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        assert(available==seen && !downloading && downloads==fetches);
        [FPUpdates finish:feed tag:@"2.0.0" error:nil manual:NO];
        [FPUpdates finish:feed tag:nil error:nil manual:NO];
        assert(available==seen && !downloading && downloads==fetches);
        [testDefaults removeAllObjects];

        [NSApplication sharedApplication];
        NSURL *real=[NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString]];
        assert([NSData.data writeToURL:real atomically:NO]);
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        complete(real);
        assert(cached==real);
        duringOffer=^{
            [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        };
        [FPUpdates offer:real release:available];
        assert(!prepared && downloading && alerts==5);
        complete(real);
        duringOffer=^{
            [FPUpdates finish:feed tag:tagOf(feed) error:nil manual:NO];
            complete([NSURL fileURLWithPath:@"/tmp/new.dmg"]);
        };
        [FPUpdates offer:cached release:available];
        assert(!prepared && questions==2 && downloading);
        // The button re-checks the new version. A feed arriving meanwhile
        // does not start a second download.
        int running=downloads;
        [testDefaults removeAllObjects];
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        assert(downloads==running && downloading);
        complete(real);
        assert(prepared==1 && questions==3);

        // If the cached file disappears while the question is open, download
        // it again instead of failing the installation.
        int fetched=downloads;
        duringOffer=^{ assert([NSFileManager.defaultManager removeItemAtURL:real error:nil]); };
        [FPUpdates offer:real release:available];
        assert(prepared==1 && questions==4 && downloads==fetched+1 && downloading);
        assert([NSData.data writeToURL:real atomically:NO]);
        complete(real);
        assert(questions==5 && prepared==2);
        assert([NSFileManager.defaultManager removeItemAtURL:real error:nil]);

        [ManualUpdates finish:data tag:tagOf(data) error:nil manual:YES];
        complete(nil);
        assert(searches==3 && !cached);

        // A DMG found in Downloads while the same version is checked again
        // is offered when the check ends; the watch is not stopped before.
        NSURL *browser=[NSURL fileURLWithPath:@"/tmp/browser.dmg"];
        int asked=questions, installs=prepared;
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        assert(downloading && available);
        before=stops;
        [FPUpdates found:browser release:available];
        [FPUpdates found:browser release:available];
        assert(stops==before && questions==asked && prepared==installs);
        complete(nil);
        assert(questions==asked+1 && prepared==installs+1 && installed==browser && stops==before+1);
        // Without a check in progress it is offered at once.
        [FPUpdates found:browser release:available];
        assert(questions==asked+2 && prepared==installs+2);

        // An unsigned feed never replaces a verified, signed update, even a
        // newer one.
        trusted=NO;
        NSDictionary *signedRelease=available;
        NSURL *signedImage=cached;
        fetched=downloads;
        NSMutableDictionary *newer=base.mutableCopy;
        newer[@"version"]=@"9.0.0";
        [FPUpdates finish:json(newer) tag:@"9.0.0" error:nil manual:NO];
        assert(available==signedRelease && cached==signedImage && downloads==fetched && !downloading);
        // A feed whose release page is not its own tag page is rejected.
        NSMutableDictionary *page=[NSJSONSerialization JSONObjectWithData:json(newer) options:NSJSONReadingMutableContainers error:nil];
        page[@"url"]=@"https://github.com/younghyundev/figma-plus/releases/download/v9.0.0/evil.dmg";
        available=nil;
        [FPUpdates finish:[NSJSONSerialization dataWithJSONObject:page options:0 error:nil] tag:@"9.0.0" error:nil manual:NO];
        assert(!available);

        // Without a valid signature only the release page is offered: no
        // download, Downloads watch or DMG chooser.
        cached=nil;
        int searched=searches;
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        assert(downloads==fetched && !downloading && available && !available[@"sha256"] &&
               !available[@"dmg"] && !available[@"signature"] && !cached);
        [FPUpdates show:nil];
        assert(searches==searched && lastButtons==2 && !watches);
        trusted=YES;

        // While the feed is being fetched, the button reports progress and
        // starts nothing.
        available=nil;
        cached=nil;
        [testDefaults removeAllObjects];
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        complete(file);
        assert(cached==file);
        holdFeed=YES;
        feed=data;
        int shown=alerts;
        fetched=downloads;
        [FPUpdates check:nil];
        assert(busy && feedDone);
        [FPUpdates show:nil];
        assert(alerts==shown+1 && downloads==fetched);
        holdFeed=NO;
        void (^arrive)(NSData *,NSString *,NSString *)=feedDone;
        feedDone=nil;
        arrive(data,tagOf(data),nil);
        assert(!busy && downloads==fetched+1 && downloading);
        // A late completion of an older request changes nothing.
        void (^older)(NSURL *)=complete;
        NSMutableDictionary *third=base.mutableCopy;
        third[@"version"]=@"3.0.0";
        [FPUpdates finish:json(third) tag:@"3.0.0" error:nil manual:NO];
        assert(downloads==fetched+1 && downloading);
        complete(file);
        // finish: did not start a second download while one ran.
        assert([available[@"version"] isEqual:@"2.0.0"] && !downloading);
        [FPUpdates finish:json(third) tag:@"3.0.0" error:nil manual:NO];
        assert(downloads==fetched+2 && downloading && !available);
        older(file);
        assert(downloading && !available);
        complete(file);
        assert([available[@"version"] isEqual:@"3.0.0"] && cached==file);
        // A completion below the newest signed release seen is dropped.
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        assert([testDefaults[@"FPUpdateHighestSignedVersion"] isEqual:@"3.0.0"] && [available[@"version"] isEqual:@"3.0.0"]);
        available=nil;
        [testDefaults removeAllObjects];
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        testDefaults[@"FPUpdateHighestSignedVersion"]=@"3.0.0";
        complete(file);
        assert(!downloading && !available);
        [testDefaults removeAllObjects];

        // An install in progress keeps the result of a late feed away.
        installing=YES;
        fetched=downloads;
        [FPUpdates finish:json(third) tag:@"3.0.0" error:nil manual:NO];
        assert(downloads==fetched && !available);
        installing=NO;

        // While a quit is decided, update dialogs wait; a canceled quit shows
        // the latest one.
        [FPUpdates finish:data tag:tagOf(data) error:nil manual:NO];
        complete(file);
        quitting=YES;
        int asked2=questions;
        shown=alerts;
        [FPUpdates show:nil];
        [FPUpdates report:0 error:nil];
        [FPUpdates download:available];
        assert(!inProgress() || (questions==asked2 && alerts==shown));
        assert(questions==asked2 && alerts==shown && downloads==fetched+1);
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.6]];
        assert(questions==asked2);
        quitting=NO;
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.6]];
        assert(questions==asked2+1 && lastButtons==3);
        puts("OK");
    }
}
