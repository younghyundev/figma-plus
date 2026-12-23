// clang -fobjc-arc -framework AppKit -framework Security tools/test_self_update.m -o /tmp/test-update
// /tmp/test-update verify <latest.json> <X9.63 key hex> checks a feed signed elsewhere.
#import <Foundation/Foundation.h>
static NSMutableDictionary *fixtureDefaults;
#define FP_UPDATE_DEFAULTS fixtureDefaults
static NSArray<NSData *> *fixtureKeys;
static NSArray<NSData *> *testKeys(void) { return fixtureKeys; }
#define FP_TRUSTED_KEYS testKeys
#import "../src/update_signature.m"
#import "../src/self_update.m"
#import "../src/unsaved.m"
static NSURL *cacheRoot;
@interface NSFileManager (FixtureCache)
- (NSArray *)fixtureURLs:(NSSearchPathDirectory)dir inDomains:(NSSearchPathDomainMask)mask;
@end
@implementation NSFileManager (FixtureCache)
- (NSArray *)fixtureURLs:(NSSearchPathDirectory)dir inDomains:(NSSearchPathDomainMask)mask {
    return @[cacheRoot];
}
@end
#define URLsForDirectory fixtureURLs
#import "../src/update_download.m"
#undef URLsForDirectory
#import "test_exit.h"

// No application or real quit dialogs in the standalone fixture.
static int quitting;
int fp_quit_in_progress(void) { return quitting; }
int fp_request_quit(void) { return 0; }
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

static SecKeyRef signingKey;

static NSString *signBytes(NSData *message) {
    NSData *signature=CFBridgingRelease(SecKeyCreateSignature(signingKey,
        kSecKeyAlgorithmECDSASignatureMessageX962SHA256,(__bridge CFDataRef)message,NULL));
    return [signature base64EncodedStringWithOptions:0];
}

static NSDictionary *sign(NSDictionary *release) {
    NSMutableDictionary *signed_=[release mutableCopy];
    NSData *message=fp_release_message(release);
    assert(message);
    signed_[@"signature"]=signBytes(message);
    return signed_;
}

static void testSignature(void) {
    NSDictionary *spec=@{(id)kSecAttrKeyType:(id)kSecAttrKeyTypeECSECPrimeRandom,(id)kSecAttrKeySizeInBits:@256};
    signingKey=SecKeyCreateRandomKey((__bridge CFDictionaryRef)spec,NULL);
    SecKeyRef pub=SecKeyCopyPublicKey(signingKey);
    fixtureKeys=@[CFBridgingRelease(SecKeyCopyExternalRepresentation(pub,NULL))];
    CFRelease(pub);
    assert(fixtureKeys[0].length==65 && fp_update_keys_ok() && builtInKeys().count==1);
    NSString *hash=[@"" stringByPaddingToLength:64 withString:@"c" startingAtIndex:0];
    NSString *dmg=[releases stringByAppendingString:@"/download/v1.2.3/figma-plus-1.2.3-universal.dmg"];
    NSString *page=[releases stringByAppendingString:@"/tag/v1.2.3"];
    NSDictionary *release=@{@"version":@"1.2.3",@"sha256":hash,@"dmg":dmg,@"url":page};
    NSString *expected=[NSString stringWithFormat:@"figma-plus-update-v2\n1.2.3\n%@\n%@\n%@\n",hash,dmg,page];
    assert([fp_release_message(release) isEqual:[expected dataUsingEncoding:NSUTF8StringEncoding]]);
    NSDictionary *good=sign(release);
    assert(fp_release_signed(good) && fp_release_signed_by(good,fixtureKeys));
    // A second key in the list still verifies, for key rotation.
    assert(fp_release_signed_by(good,@[builtInKeys()[0],fixtureKeys[0]]));
    assert(!fp_release_signed_by(good,builtInKeys()) && !fp_release_signed_by(good,@[]));
    assert(!fp_release_signed(release) && !fp_release_signed(nil) && !fp_release_signed((id)@"x"));
    NSMutableArray *bad=[NSMutableArray array];
    for (NSString *field in @[@"version",@"sha256",@"dmg",@"url",@"signature"]) {
        NSMutableDictionary *copy=[good mutableCopy];
        [copy removeObjectForKey:field];
        [bad addObject:copy];
    }
    NSString *other=[@"" stringByPaddingToLength:64 withString:@"d" startingAtIndex:0];
    NSString *sig=good[@"signature"];
    for (NSArray *change in @[@[@"version",@"1.2.4"],@[@"sha256",other],@[@"sha256",hash.uppercaseString],
          @[@"dmg",[dmg stringByAppendingString:@"?x"]],@[@"version",@123],@[@"signature",@123],
          @[@"url",[page stringByAppendingString:@"-fake"]],@[@"url",[releases stringByAppendingString:@"/tag/v1.2.4"]],
          @[@"url",[releases stringByAppendingString:@"/download/v1.2.3/evil.dmg"]],
          @[@"signature",[sig stringByAppendingString:@"\n"]],@[@"signature",[@" " stringByAppendingString:sig]],
          @[@"signature",@"!!!!"],@[@"signature",[@"" stringByPaddingToLength:200 withString:@"A" startingAtIndex:0]],
          @[@"signature",sign(@{@"version":@"1.2.3",@"sha256":other,@"dmg":dmg,@"url":page})[@"signature"]]]) {
        NSMutableDictionary *copy=[good mutableCopy];
        copy[change[0]]=change[1];
        [bad addObject:copy];
    }
    for (NSDictionary *item in bad) assert(!fp_release_signed(item));
    // A validly signed message still needs the tag page of its own version.
    for (NSString *wrong in @[[page stringByAppendingString:@"-fake"],[releases stringByAppendingString:@"/tag/v1.2.4"],
                              [releases stringByAppendingString:@"/download/v1.2.3/evil.dmg"]]) {
        NSString *text=[NSString stringWithFormat:@"figma-plus-update-v2\n1.2.3\n%@\n%@\n%@\n",hash,dmg,wrong];
        NSMutableDictionary *item=[release mutableCopy];
        item[@"url"]=wrong;
        item[@"signature"]=signBytes([text dataUsingEncoding:NSUTF8StringEncoding]);
        assert(!fp_release_signed(item));
    }
    NSString *nullDmg=[releases stringByAppendingString:@"/download/v(null)/figma-plus-(null)-universal.dmg"];
    assert(!fp_valid_dmg(nullDmg,nil) && !fp_valid_dmg(dmg,@1) && !fp_valid_dmg(nil,@"1.2.3") && fp_valid_dmg(dmg,@"1.2.3"));
}

static BOOL marked(NSURL *app) {
    return getxattr(app.fileSystemRepresentation,"com.apple.quarantine",NULL,0,0,0)>=0;
}

static void testDownload(NSURL *root, NSURL *image, NSString *hash) {
    assert(permitted([NSURL URLWithString:@"https://release-assets.githubusercontent.com/a?sig=x"]));
    assert(permitted([NSURL URLWithString:@"https://github.com/younghyundev/figma-plus/releases/download/v1.2.3/latest.json"]));
    NSString *feed=@"https://github.com/younghyundev/figma-plus/releases/download/v1.2.3/latest.json";
    for (NSString *bad in @[@"http://objects.githubusercontent.com/a",
          @"https://objects.githubusercontent.com.evil.test/a",
          @"https://github.com/other/repo/releases/download/v1/x",
          @"https://evil@objects.githubusercontent.com/x", @"https://objects.githubusercontent.com:443/x",
          @"https://objects.githubusercontent.com/a#x",
          @"https://github.com/younghyundev/figma-plus/releases/download/x/download/v1.2.3/latest.json",
          @"https://github.com/younghyundev/figma-plus/releases/download/v1.2.3/../v1.2.3/latest.json",
          @"https://github.com/younghyundev/figma-plus/releases/download/v1.2.3/latest%2Ejson",
          @"https://github.com/younghyundev/figma-plus/releases/download/v1.2.3/latest.json/x",
          @"https://GitHub.com/younghyundev/figma-plus/releases/download/v1.2.3/latest.json",
          @"https://www.github.com/younghyundev/figma-plus/releases/download/v1.2.3/latest.json",
          [feed stringByAppendingString:@"?x"],[feed stringByAppendingString:@"?"],[feed stringByAppendingString:@"#x"],
          [feed stringByReplacingOccurrencesOfString:@"https://" withString:@"https://a@"],
          [feed stringByReplacingOccurrencesOfString:@"github.com" withString:@"github.com:443"]])
        assert(!permitted([NSURL URLWithString:bad]));
    cacheRoot=root;
    NSURL *dir=folder();
    assert([fm createDirectoryAtURL:dir withIntermediateDirectories:YES attributes:nil error:nil]);
    NSURL *target=child(dir,@"figma-plus-1.10.0-universal.dmg");
    NSURL *older=child(dir,@"figma-plus-1.9.0-universal.dmg");
    NSURL *other=child(dir,@"other.dmg");
    for (NSURL *url in @[other,older,target]) assert([fm copyItemAtURL:image toURL:url error:nil]);
    prune(dir,@"1.0.0",nil);
    assert(![fm fileExistsAtPath:older.path] && [fm fileExistsAtPath:target.path]);
    prune(dir,@"1.10.0",nil);
    assert(![fm fileExistsAtPath:target.path] && [fm fileExistsAtPath:other.path]);
    NSURLSession *session=[NSURLSession sessionWithConfiguration:NSURLSessionConfiguration.ephemeralSessionConfiguration];
    NSURLSessionDataTask *task=[session dataTaskWithURL:image];
    NSURLRequest *bad=[NSURLRequest requestWithURL:[NSURL URLWithString:@"https://example.invalid/"]];
    NSHTTPURLResponse *redirect=[[NSHTTPURLResponse alloc] initWithURL:bad.URL statusCode:302 HTTPVersion:nil headerFields:nil];
    FPTransfer *blocked=[FPTransfer new];
    __block int calls=0;
    [blocked URLSession:session task:task willPerformHTTPRedirection:redirect newRequest:bad
        completionHandler:^(NSURLRequest *r){ assert(!r); calls++; }];
    void (^reject)(NSURLSessionResponseDisposition)=^(NSURLSessionResponseDisposition d){
        assert(d==NSURLSessionResponseCancel); calls++;
    };
    [blocked URLSession:session dataTask:task didReceiveResponse:redirect completionHandler:reject];
    // The feed remembers the tag that latest/download/latest.json resolved to.
    FPTransfer *feedTransfer=[FPTransfer new];
    NSURLRequest *tagged=[NSURLRequest requestWithURL:[NSURL URLWithString:
        @"https://github.com/younghyundev/figma-plus/releases/download/v1.2.3/latest.json"]];
    NSURLRequest *asset=[NSURLRequest requestWithURL:[NSURL URLWithString:@"https://release-assets.githubusercontent.com/a?sig=x"]];
    for (NSURLRequest *next in @[tagged,asset,bad])
        [feedTransfer URLSession:session task:task willPerformHTTPRedirection:redirect newRequest:next
            completionHandler:^(NSURLRequest *r){ assert((r!=nil)==(next!=bad)); }];
    assert([feedTransfer.tag isEqual:@"1.2.3"]);
    assert([blocked.problem isEqual:@"HTTP 302"]);
    FPTransfer *large=[FPTransfer new];
    large.limit=10;
    NSHTTPURLResponse *response=[[NSHTTPURLResponse alloc] initWithURL:bad.URL statusCode:200 HTTPVersion:@"HTTP/1.1"
        headerFields:@{@"Content-Length":@"11"}];
    [large URLSession:session dataTask:task didReceiveResponse:response completionHandler:reject];
    assert(large.problem && calls==3);
    for (NSNumber *mode in @[@0,@1,@2,@3]) {
        BOOL success=mode.intValue==3;
        if (mode.intValue==2)
            assert([fm createDirectoryAtURL:target withIntermediateDirectories:NO attributes:nil error:nil]);
        __block BOOL finished=NO;
        FPTransfer *transfer=imageTransfer(target,mode.intValue==1 ? hash.uppercaseString : hash,^(NSURL *result){
            assert((result!=nil)==success && NSThread.isMainThread);
            finished=YES;
        });
        transfer.limit=imageLimit;
        [transfer URLSession:session dataTask:task didReceiveData:[NSData dataWithContentsOfURL:image]];
        NSMutableArray *names=[[fm contentsOfDirectoryAtPath:dir.path error:nil] mutableCopy];
        [names removeObjectsInArray:@[other.lastPathComponent,target.lastPathComponent]];
        assert(names.count==1);
        NSURL *temp=child(dir,names.firstObject);
        assert([names.firstObject hasPrefix:@"figma-plus-part-"]);
        NSURL *stale=child(dir,[@"figma-plus-part-" stringByAppendingString:NSUUID.UUID.UUIDString]);
        assert([fm copyItemAtURL:image toURL:stale error:nil]);
        fp_clean_updates(@"1.0.0");
        dispatch_sync(cacheQueue(),^{});
        assert(![fm fileExistsAtPath:stale.path] && [fm fileExistsAtPath:temp.path]);
        dispatch_suspend(cacheQueue());
        [transfer URLSession:session task:task didCompleteWithError:mode.intValue==0 ?
            [NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorCancelled userInfo:nil] : nil];
        assert([fm fileExistsAtPath:temp.path]);
        dispatch_resume(cacheQueue());
        NSDate *deadline=[NSDate dateWithTimeIntervalSinceNow:5];
        while (!finished && deadline.timeIntervalSinceNow>0)
            [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]];
        assert(finished && ![fm fileExistsAtPath:temp.path]);
        if (mode.intValue==2) assert([fm removeItemAtURL:target error:nil]);
        assert([fm fileExistsAtPath:target.path]==success);
    }
    // A link swapped in for the temporary name never receives the download,
    // is not published and is not removed: the cache file comes from the
    // descriptor that was written and hashed.
    assert([fm removeItemAtURL:target error:nil]);
    NSData *before=[NSData dataWithContentsOfURL:other];
    __block BOOL swapped=NO;
    FPTransfer *transfer=imageTransfer(target,hash,^(NSURL *result){
        assert([result.path isEqual:target.path]);
        swapped=YES;
    });
    transfer.limit=imageLimit;
    NSMutableArray *names=[[fm contentsOfDirectoryAtPath:dir.path error:nil] mutableCopy];
    [names removeObjectsInArray:@[other.lastPathComponent,target.lastPathComponent]];
    NSURL *temp=child(dir,names.firstObject);
    assert(names.count==1 && [fm removeItemAtURL:temp error:nil]);
    assert([fm createSymbolicLinkAtURL:temp withDestinationURL:other error:nil]);
    [transfer URLSession:session dataTask:task didReceiveData:[NSData dataWithContentsOfURL:image]];
    [transfer URLSession:session task:task didCompleteWithError:nil];
    while (!swapped) [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]];
    assert([[NSData dataWithContentsOfURL:other] isEqual:before]);
    assert([[fm attributesOfItemAtPath:target.path error:nil].fileType isEqual:NSFileTypeRegular]);
    assert([[NSData dataWithContentsOfURL:target] isEqual:[NSData dataWithContentsOfURL:image]]);
    assert([[fm attributesOfItemAtPath:temp.path error:nil].fileType isEqual:NSFileTypeSymbolicLink]);
    assert([fm removeItemAtURL:temp error:nil] && [fm removeItemAtURL:target error:nil]);

    NSURL *link=child(dir,[@"figma-plus-part-" stringByAppendingString:NSUUID.UUID.UUIDString]);
    NSURL *sub=child(dir,[@"figma-plus-part-" stringByAppendingString:NSUUID.UUID.UUIDString]);
    assert([fm createSymbolicLinkAtURL:link withDestinationURL:other error:nil]);
    assert([fm createDirectoryAtURL:sub withIntermediateDirectories:NO attributes:nil error:nil]);
    NSString *url=[base stringByAppendingString:@"/download/v1.10.0/figma-plus-1.10.0-universal.dmg"];
    NSDictionary *unsigned_=@{@"version":@"1.10.0",@"dmg":url,@"sha256":hash,
                              @"url":[base stringByAppendingString:@"/tag/v1.10.0"]};
    __block int hits=0;
    // Without a valid signature nothing is requested or reused.
    assert([fm copyItemAtURL:image toURL:target error:nil]);
    fp_fetch_image(unsigned_,^(NSURL *result){ assert(!result); hits++; });
    fp_fetch_image(sign(unsigned_),^(NSURL *result){
        assert(NSThread.isMainThread && [result.path isEqual:target.path]);
        hits++;
    });
    NSDate *end=[NSDate dateWithTimeIntervalSinceNow:3];
    while (hits<2 && end.timeIntervalSinceNow>0)
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]];
    assert(hits==2 && [fm fileExistsAtPath:link.path] && [fm fileExistsAtPath:sub.path]);
    FPTransfer *limited=[FPTransfer new];
    limited.limit=1;
    [limited URLSession:session dataTask:task didReceiveData:[@"xx" dataUsingEncoding:NSUTF8StringEncoding]];
    [session invalidateAndCancel];
    assert(limited.problem && !limited.count);
}

int main(int argc, char **argv) {
    @autoreleasepool {
        fp_test_exit_quietly();
        fixtureDefaults=[NSMutableDictionary dictionary];
        if (argc==4 && !strcmp(argv[1],"verify")) {
            NSData *data=[NSData dataWithContentsOfFile:@(argv[2])];
            id json=data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
            NSData *key=bytes(@(argv[3]));
            return json && key && fp_release_signed_by(json,@[key]) ? 0 : 1;
        }
        testSignature();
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
        // Hosted runners sometimes report a busy resource on the first try.
        BOOL created=NO;
        for (int i=0;i<3 && !created;i++) created=run(@"/usr/bin/hdiutil",@[@"create",@"-format",@"UDZO",@"-srcfolder",folder,image.path]);
        assert(created);
        NSString *hash=digest(image,nil);
        assert(fp_valid_hash(hash) && !fp_valid_hash(hash.uppercaseString));
        testDownload(root,image,hash);
        NSString *dmg=[releases stringByAppendingString:@"/download/v1.2.3/figma-plus-1.2.3-universal.dmg"];
        NSString *page=[releases stringByAppendingString:@"/tag/v1.2.3"];
        NSDictionary *release=sign(@{@"version":version,@"sha256":hash,@"dmg":dmg,@"url":page});
        NSString *zeros=[@"" stringByPaddingToLength:64 withString:@"0" startingAtIndex:0];
        NSDictionary *bad=sign(@{@"version":version,@"sha256":zeros,@"dmg":dmg,@"url":page});
        NSMutableDictionary *unsigned_=[release mutableCopy];
        [unsigned_ removeObjectForKey:@"signature"];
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
        assert([prepare(image,unsigned_,identifier,job) isEqual:signatureError()] && ![fm fileExistsAtPath:stage.path]);
        assert(cleanup(job));
        __block NSString *refused=nil;
        fp_prepare_install(image,unsigned_,^(NSString *message){ refused=message; });
        assert([refused isEqual:signatureError()] && !preparing);
        job=fixture(root,stage);
        assert([prepare(image,bad,identifier,job) isEqual:text(@"The DMG checksum doesn’t match.",@"DMG 체크섬이 일치하지 않습니다.")] && ![fm fileExistsAtPath:stage.path]);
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
        assert(!pending && !destination);
        assert(!fp_install_pending() && ![fm fileExistsAtPath:child(root,@"cancel").path]);
        assert([info(app)[@"CFBundleShortVersionString"] isEqual:version]);
        NSURL *dir=child(root,@"preparing");
        assert([fm createDirectoryAtURL:dir withIntermediateDirectories:YES attributes:nil error:nil]);
        for (NSNumber *failed in @[@NO,@YES]) {
            fake(child(dir,@"new.app"),version);
            preparing=job=fixture(root,child(dir,@"new.app"));
            NSString *problem=runPreparation(job,^NSString *{ return failed.boolValue ? @"error" : nil; });
            quitting=1;
            completePreparation(job,app,problem,^(NSString *message){ assert(0); });
            assert(fp_install_pending());
            quitting=0;
            assert(!fp_install_pending() && !destination);
            assert(![fm fileExistsAtPath:job.work.path] && ![fm fileExistsAtPath:dir.path]);
        }

        assert([fm createDirectoryAtURL:dir withIntermediateDirectories:YES attributes:nil error:nil]);
        preparing=job=fixture(root,child(dir,@"new.app"));
        // With no NSApp the terminate request returns without a quit callback.
        fake(job.stage,version);
        __block BOOL warned=NO;
        fp_prepare_install(image,release,^(NSString *message){ warned=message.length>0; });
        assert(warned && preparing==job);
        assert(cleanup(job));
        completePreparation(job,app,nil,^(NSString *message){ assert(0); });
        assert(!fp_install_pending() && !destination && ![fm fileExistsAtPath:dir.path]);
        assert([fm createDirectoryAtURL:dir withIntermediateDirectories:YES attributes:nil error:nil]);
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
        fp_exit_install(1);
        // fp_exit_install waits up to 2 s for the worker, then leaves cleanup to
        // a helper. A busy Mac can take longer to detach the DMG, so wait here.
        assert(!dispatch_group_wait(job.worker,dispatch_time(DISPATCH_TIME_NOW,10*NSEC_PER_SEC)) && stopped);
        assert(job.cancelled && ![fm fileExistsAtPath:job.work.path] && ![fm fileExistsAtPath:dir.path]);
        assert([fm fileExistsAtPath:image.path] && [fm fileExistsAtPath:app.path]);
        assert([fm removeItemAtURL:root error:nil]);
        puts("OK");
    }
}
