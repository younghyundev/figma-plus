// clang -fobjc-arc -framework AppKit tools/test_self_update.m -o /tmp/test-update
#import "../src/self_update.m"
#import "../src/unsaved.m"
#import <assert.h>

// No application or real quit dialogs in the standalone fixture.
int fp_quit_in_progress(void) { return 1; }
int fp_korean(void) { return 0; }
void fp_begin_quit(void) {}
@implementation FPAlert
- (NSButton *)dismissButtonForEvent:(NSEvent *)event { return nil; }
- (NSButton *)smokeEscape { return nil; }
@end

static NSURL *child(NSURL *dir, NSString *name) {
    return [dir URLByAppendingPathComponent:name];
}

static FPPreparation *fixture(NSURL *root, NSURL *stage) {
    FPPreparation *job=[FPPreparation new];
    job.stage=stage;
    job.work=child(root,NSUUID.UUID.UUIDString);
    assert([fm createDirectoryAtURL:job.work withIntermediateDirectories:NO attributes:nil error:nil]);
    return job;
}

static void fake(NSURL *url, NSString *version) {
    assert([fm createDirectoryAtURL:child(url,@"Contents") withIntermediateDirectories:YES attributes:nil error:nil]);
    NSDictionary *plist=@{@"CFBundleIdentifier":@"test.invalid.fixture", @"CFBundleShortVersionString":version};
    assert([plist writeToURL:child(url,@"Contents/Info.plist") error:nil]);
}

static BOOL marked(NSURL *app) {
    return getxattr(app.fileSystemRepresentation,"com.apple.quarantine",NULL,0,0,0)>=0;
}

int main(void) {
    @autoreleasepool {
        NSString *version=@"1.2.3", *identifier=@"test.invalid.fixture";
        assert(matches(@"figma-plus-1.2.3-universal.dmg",version));
        assert(matches(@"figma-plus-1.2.3-universal (12).dmg",version));
        assert(matches(@"figma-plus-1.2.3-universal(1).dmg",version));
        assert(matches(@"figma-plus-1.2.3-universal-1.dmg",version));
        assert(!matches(@"figma-plus-1.2.3-universal-1.dmg.part",version));
        assert(!matches(@"figma-plus-1.2.4-universal(1).dmg",version));
        for (NSString *suffix in @[@".part",@".download",@".crdownload",@"x"])
            assert(!matches([@"figma-plus-1.2.3-universal.dmg" stringByAppendingString:suffix],version));
        assert(!matches(@"figma-plus-1.2.4-universal.dmg",version));
        assert(!fp_valid_hash(nil) && !fp_valid_hash(@42) && !fp_valid_hash(@"abc"));
        NSURL *root=child([NSURL fileURLWithPath:NSTemporaryDirectory()],NSUUID.UUID.UUIDString);
        NSURL *folder=child(root,@"payload"), *source=child(folder,@"figma-plus.app");
        NSURL *stage=child(root,@"stage.app"), *app=child(root,@"running.app"), *bin=child(root,@"old.app");
        fake(source,version);
        fake(app,@"1");
        assert(candidate(source,app,identifier));
        assert(!candidate(app,app,identifier) && !candidate(source,app,@"wrong"));
        for (NSString *part in @[@"target",@".Trash",@".Trashes",@"AppTranslocation"]) {
            NSURL *other=child(child(root,part),@"other.app");
            fake(other,version);
            assert(!candidate(other,app,identifier));
        }
        assert(!candidate([NSURL fileURLWithPath:@"/Volumes/fixture/other.app"],app,identifier));
        assert(!setxattr(source.fileSystemRepresentation,"com.apple.quarantine","0081;0;test;",12,0,0));
        assert(copyVerified(source,stage,@"wrong",version,nil) && ![fm fileExistsAtPath:stage.path]);
        assert(copyVerified(source,stage,identifier,@"wrong",nil) && ![fm fileExistsAtPath:stage.path]);
        assert(!copyVerified(source,stage,identifier,version,nil) && marked(source) && !marked(stage));
        Trash trash=^BOOL(NSURL *url,NSURL **old,NSError **error){
            *old=bin;
            return [fm moveItemAtURL:url toURL:bin error:error];
        };
        NSError *error=nil;
        assert(!replaceApp(app,child(root,@"missing"),trash,&error));
        assert([info(app)[@"CFBundleShortVersionString"] isEqual:@"1"]);
        assert(replaceApp(app,stage,trash,&error));
        assert([info(app)[@"CFBundleShortVersionString"] isEqual:version]);
        assert([info(bin)[@"CFBundleShortVersionString"] isEqual:@"1"]);
        NSURL *image=child(root,@"fixture.dmg");
        assert(run(@"/usr/bin/hdiutil",@[@"create",@"-format",@"UDZO",@"-srcfolder",folder,image.path]));
        NSString *hash=digest(image,nil);
        assert(fp_valid_hash(hash) && !fp_valid_hash(hash.uppercaseString));
        NSDictionary *release=@{@"version":version,@"sha256":hash};
        NSDictionary *bad=@{@"version":version,@"sha256":hash.uppercaseString};
        NSURL *downloads=child(root,@"downloads");
        assert([fm createDirectoryAtURL:downloads withIntermediateDirectories:NO attributes:nil error:nil]);
        NSURL *blocked=child(child(root,@"AppTranslocation"),@"blocked.app");
        NSURL *match=child(downloads,@"figma-plus-1.2.3-universal.dmg");
        assert([fm copyItemAtURL:image toURL:match error:nil]);
        __block int misses=0;
        void (^miss)(NSURL *)=^(NSURL *url){ assert(!url); misses++; };
        findImage(blocked,downloads,release,NO,miss);
        findImage(blocked,downloads,release,YES,miss);
        assert(!watcher && misses==1);
        assert([fm removeItemAtURL:match error:nil]);
        findImage(app,downloads,release,YES,miss);
        NSTimer *timer=watcher;
        findImage(app,downloads,release,NO,miss);
        assert(timer.valid && timer==watcher && misses==2);
        fp_watch_release_changed(release,[release mutableCopy]);
        assert(timer.valid && timer==watcher);
        fp_watch_release_changed(release,@{@"version":@"1.2.4"});
        assert(!timer.valid && !watcher);

        FPPreparation *job=fixture(root,stage);
        assert(prepare(image,bad,identifier,job) && ![fm fileExistsAtPath:stage.path]);
        assert(cleanup(job));
        job=fixture(root,stage);
        assert(prepare(image,release,@"wrong",job) && ![fm fileExistsAtPath:stage.path]);
        assert(cleanup(job));
        job=fixture(root,stage);
        assert(!prepare(image,release,identifier,job) && !marked(stage));
        assert([fm fileExistsAtPath:image.path]);
        assert(cleanup(job));
        destination=app;
        pending=child(child(root,@"cancel"),@"stage.app");
        fake(pending,@"2");
        fp_reply_quit(0);
        assert(pending && [fm fileExistsAtPath:pending.path]);
        fp_finish_install(NO);
        assert(!fp_install_pending() && ![fm fileExistsAtPath:child(root,@"cancel").path]);
        assert([info(app)[@"CFBundleShortVersionString"] isEqual:version]);
        NSURL *dir=child(root,@"preparing");
        assert([fm createDirectoryAtURL:dir withIntermediateDirectories:NO attributes:nil error:nil]);
        for (NSNumber *failed in @[@NO,@YES]) {
            fake(child(dir,@"new.app"),version);
            preparing=job=fixture(root,child(dir,@"new.app"));
            NSString *problem=runPreparation(job,^NSString *{ return failed.boolValue ? @"error" : nil; });
            completePreparation(job,app,problem,^(NSString *message){ assert(0); });
            assert(!fp_install_pending() && !destination);
            assert(![fm fileExistsAtPath:job.work.path] && ![fm fileExistsAtPath:dir.path]);
        }

        assert([fm createDirectoryAtURL:dir withIntermediateDirectories:NO attributes:nil error:nil]);
        preparing=job=fixture(root,child(dir,@"new.app"));
        dispatch_semaphore_t mounted=dispatch_semaphore_create(0);
        __block BOOL stopped=NO;
        dispatch_group_async(job.worker,dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0),^{
            runPreparation(job,^NSString *{
                assert(!prepare(image,release,identifier,job));
                assert([fm fileExistsAtPath:child(job.work,@"mount/figma-plus.app").path]);
                dispatch_semaphore_signal(mounted);
                while (!job.cancelled) usleep(1000);
                assert([fm fileExistsAtPath:job.stage.path]);
                // A cancelled job must stop before accessing even a missing input.
                assert(!prepare(child(root,@"missing"),release,identifier,job));
                stopped=YES;
                return nil;
            });
        });
        dispatch_semaphore_wait(mounted,DISPATCH_TIME_FOREVER);
        fp_finish_install(YES);
        assert(!dispatch_group_wait(job.worker,DISPATCH_TIME_NOW) && stopped);
        assert(job.cancelled && ![fm fileExistsAtPath:job.work.path] && ![fm fileExistsAtPath:dir.path]);
        assert([fm fileExistsAtPath:image.path] && [fm fileExistsAtPath:app.path]);
        assert([fm removeItemAtURL:root error:nil]);
        puts("OK");
    }
}
