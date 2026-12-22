#import "self_update.h"
#import <CommonCrypto/CommonDigest.h>
#import <sys/mount.h>
#import <sys/xattr.h>
#import <unistd.h>

#define text fp_update_text
#define fm NSFileManager.defaultManager

NSString *fp_update_text(NSString *en, NSString *ko) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"] ? ko : en;
}

BOOL fp_valid_hash(id hash) {
    return [hash isKindOfClass:NSString.class] && [hash length]==64 &&
        [hash rangeOfCharacterFromSet:[NSCharacterSet characterSetWithCharactersInString:@"0123456789abcdef"].invertedSet].location==NSNotFound;
}

static BOOL matches(NSString *name, NSString *version) {
    NSString *base=[NSString stringWithFormat:@"figma-plus-%@-universal",version];
    if (![name hasPrefix:base]) return NO;
    NSString *suffix=[name substringFromIndex:base.length];
    return [suffix rangeOfString:@"^( ?[(][0-9]+[)]|-[0-9]+)?[.]dmg\\z" options:NSRegularExpressionSearch].location==0;
}

static NSTimer *watcher;
static NSURL *rejected;
static NSDictionary *rejectedAttributes;

void fp_stop_watch(void) {
    [watcher invalidate];
    watcher=nil;
}

static NSString *locationError(NSURL *app);

static void findImage(NSURL *app, NSURL *folder, NSDictionary *release, BOOL watch, void (^found)(NSURL *)) {
    if (locationError(app)) {
        if (!watch) found(nil);
        return;
    }
    if (watch) fp_stop_watch();
    NSDate *until=[NSDate dateWithTimeIntervalSinceNow:1800];
    __block NSDictionary *previous=@{};
    void (^scan)(NSTimer *)=^(NSTimer *timer) {
        if (timer && until.timeIntervalSinceNow<=0) { fp_stop_watch(); return; }
        NSMutableDictionary *seen=[NSMutableDictionary dictionary];
        NSURL *best=nil;
        NSDate *latest=nil;
        for (NSURL *url in [fm contentsOfDirectoryAtURL:folder includingPropertiesForKeys:nil options:0 error:nil]) {
            if (!matches(url.lastPathComponent,release[@"version"])) continue;
            NSDictionary *a=[fm attributesOfItemAtPath:url.path error:nil];
            if (![a.fileType isEqual:NSFileTypeRegular] || !a.fileSize) continue;
            if ([url isEqual:rejected] && [a isEqual:rejectedAttributes]) continue;
            seen[url]=@[a.fileModificationDate,@(a.fileSize)];
            if (timer && ![previous[url] isEqual:seen[url]]) continue;
            if (!latest || [a.fileModificationDate compare:latest]==NSOrderedDescending) {
                best=url;
                latest=a.fileModificationDate;
            }
        }
        previous=seen;
        if (best || !timer) found(best);
    };
    if (watch) watcher=[NSTimer scheduledTimerWithTimeInterval:3 repeats:YES block:scan];
    else scan(nil);
}

void fp_find_image(NSDictionary *release, BOOL watch, void (^found)(NSURL *)) {
    NSURL *folder=[NSURL fileURLWithPath:[NSHomeDirectory() stringByAppendingPathComponent:@"Downloads"]];
    findImage(NSBundle.mainBundle.bundleURL,folder,release,watch,found);
}

NSString *fp_install_location_error(void) {
    return locationError(NSBundle.mainBundle.bundleURL);
}

static BOOL run(NSString *path, NSArray *args) {
    NSTask *task=[NSTask new];
    task.executableURL=[NSURL fileURLWithPath:path];
    task.arguments=args;
    task.standardInput=NSFileHandle.fileHandleWithNullDevice;
    task.standardOutput=NSFileHandle.fileHandleWithNullDevice;
    if (![task launchAndReturnError:nil]) return NO;
    [task waitUntilExit];
    return task.terminationStatus==0;
}

@interface FPPreparation : NSObject
@property(nonatomic,strong) NSURL *work, *stage;
@property(nonatomic,strong) dispatch_group_t worker;
@property(atomic) BOOL cancelled;
@end
@implementation FPPreparation
- (instancetype)init {
    if ((self=[super init])) _worker=dispatch_group_create();
    return self;
}
@end

static NSString *digest(NSURL *file, FPPreparation *job) {
    NSInputStream *stream=[NSInputStream inputStreamWithURL:file];
    [stream open];
    CC_SHA256_CTX ctx;
    CC_SHA256_Init(&ctx);
    uint8_t bytes[65536];
    NSInteger n=0;
    while (!job.cancelled && (n=[stream read:bytes maxLength:sizeof bytes])>0) CC_SHA256_Update(&ctx,bytes,(CC_LONG)n);
    [stream close];
    if (job.cancelled || n<0) return nil;
    CC_SHA256_Final(bytes,&ctx);
    NSMutableString *hash=[NSMutableString string];
    for (int i=0;i<CC_SHA256_DIGEST_LENGTH;i++) [hash appendFormat:@"%02x",bytes[i]];
    return hash;
}

NSString *fp_image_digest(NSURL *file) { return digest(file,nil); }

// A writable disk image can also be mounted outside /Volumes.
static BOOL onImage(NSURL *app) {
    NSURL *volume=nil;
    if (![app getResourceValue:&volume forKey:NSURLVolumeURLKey error:nil]) return YES;
    if ([volume.path isEqual:@"/"] || [volume.path isEqual:@"/System/Volumes/Data"]) return NO;
    NSTask *task=[NSTask new];
    task.executableURL=[NSURL fileURLWithPath:@"/usr/bin/hdiutil"];
    task.arguments=@[@"info",@"-plist"];
    NSPipe *pipe=[NSPipe pipe];
    task.standardOutput=pipe;
    if (![task launchAndReturnError:nil]) return YES;
    NSData *data=[pipe.fileHandleForReading readDataToEndOfFile];
    [task waitUntilExit];
    NSDictionary *result=[NSPropertyListSerialization propertyListWithData:data options:0 format:nil error:nil];
    if (task.terminationStatus || !result[@"images"]) return YES;
    for (NSDictionary *image in result[@"images"])
        for (NSDictionary *entity in image[@"system-entities"])
            if ([entity[@"mount-point"] isEqual:volume.path]) return YES;
    return NO;
}

static NSString *locationError(NSURL *app) {
    if ([app.pathComponents containsObject:@"AppTranslocation"])
        return text(@"Move the app to Applications and reopen it.",@"앱을 응용 프로그램 폴더로 옮긴 뒤 다시 여세요.");
    struct statfs volume;
    if (statfs(app.fileSystemRepresentation,&volume) || (volume.f_flags & MNT_RDONLY) ||
        onImage(app))
        return text(@"Install from a writable local drive, outside the DMG.",@"DMG 밖의 쓰기 가능한 로컬 드라이브에서 설치하세요.");
    if (![app.pathExtension isEqual:@"app"] || ![fm isWritableFileAtPath:app.URLByDeletingLastPathComponent.path])
        return text(@"Can’t write to the app folder.",@"앱이 있는 폴더에 쓸 수 없습니다.");
    return nil;
}

static NSDictionary *info(NSURL *app) {
    return [NSDictionary dictionaryWithContentsOfURL:[app URLByAppendingPathComponent:@"Contents/Info.plist"] error:nil];
}

static NSString *copyVerified(NSURL *source, NSURL *stage, NSString *identifier, NSString *version, FPPreparation *job) {
    NSDictionary *plist=info(source);
    if (![plist[@"CFBundleIdentifier"] isEqual:identifier])
        return text(@"The app’s bundle ID doesn’t match.",@"앱의 번들 ID가 일치하지 않습니다.");
    if (![plist[@"CFBundleShortVersionString"] isEqual:version])
        return text(@"The app version doesn’t match.",@"앱 버전이 일치하지 않습니다.");
    NSError *error=nil;
    if (job.cancelled) return nil;
    if (![fm copyItemAtURL:source toURL:stage error:&error]) return error.localizedDescription;
    // Never follow links or remove attributes on the source image.
    __block BOOL failed=NO;
    NSDirectoryEnumerator *items=[fm enumeratorAtURL:stage includingPropertiesForKeys:nil options:0
        errorHandler:^BOOL(__unused NSURL *url,__unused NSError *err){ failed=YES; return NO; }];
    for (NSURL *file=stage;file;file=items.nextObject) {
        if (job.cancelled) return nil;
        if (removexattr(file.fileSystemRepresentation,"com.apple.quarantine",XATTR_NOFOLLOW) && errno!=ENOATTR) {
            failed=YES;
            break;
        }
    }
    return failed ? text(@"Couldn’t remove quarantine.",@"격리 표시를 지우지 못했습니다.") : nil;
}

extern int fp_quit_in_progress(void);

static FPPreparation *preparing;
static NSURL *pending, *destination;


// Only the worker touches the mount and snapshot while preparation is active.
static BOOL cleanup(FPPreparation *job) {
    NSURL *mount=[job.work URLByAppendingPathComponent:@"mount"];
    if (rmdir(mount.fileSystemRepresentation)!=0 && errno!=ENOENT &&
        !run(@"/usr/bin/hdiutil",@[@"detach",mount.path]) &&
        !run(@"/usr/bin/hdiutil",@[@"detach",@"-force",mount.path])) return NO;
    [fm removeItemAtURL:job.work error:nil];
    return YES;
}

static NSString *prepare(NSURL *image, NSDictionary *release, NSString *identifier, FPPreparation *job) {
    NSURL *snapshot=[job.work URLByAppendingPathComponent:@"update.dmg"];
    NSURL *mount=[job.work URLByAppendingPathComponent:@"mount"];
    NSError *error=nil;
    if (job.cancelled) return nil;
    if (![[fm attributesOfItemAtPath:image.path error:nil].fileType isEqual:NSFileTypeRegular])
        return text(@"Choose a DMG file.",@"DMG 파일을 선택하세요.");
    if (![fm copyItemAtURL:image toURL:snapshot error:&error]) return error.localizedDescription;
    if (job.cancelled) return nil;
    if (![[fm attributesOfItemAtPath:snapshot.path error:nil].fileType isEqual:NSFileTypeRegular] ||
        ![digest(snapshot,job) isEqual:release[@"sha256"]])
        return text(@"The DMG checksum doesn’t match.",@"DMG 체크섬이 일치하지 않습니다.");
    if (job.cancelled) return nil;
    if (![fm createDirectoryAtURL:mount withIntermediateDirectories:NO attributes:nil error:&error])
        return error.localizedDescription;
    if (!run(@"/usr/bin/hdiutil",@[@"attach",@"-readonly",@"-nobrowse",@"-mountpoint",mount.path,snapshot.path]))
        return text(@"Couldn’t mount the DMG.",@"DMG를 열지 못했습니다.");
    if (job.cancelled) return nil;
    return copyVerified([mount URLByAppendingPathComponent:@"figma-plus.app"],job.stage,identifier,release[@"version"],job);
}

static NSString *runPreparation(FPPreparation *job, NSString *(^operation)(void)) {
    NSString *problem=operation();
    if (!cleanup(job)) problem=text(@"Couldn’t eject the DMG.",@"DMG를 추출하지 못했습니다.");
    if (job.cancelled || problem) [fm removeItemAtURL:job.stage.URLByDeletingLastPathComponent error:nil];
    return problem;
}

static void completePreparation(FPPreparation *job, NSURL *app, NSString *problem, void (^failure)(NSString *)) {
    preparing=nil;
    if (job.cancelled || fp_quit_in_progress()) {
        [fm removeItemAtURL:job.stage.URLByDeletingLastPathComponent error:nil];
        return;
    }
    if (problem) { failure(problem); return; }
    pending=job.stage;
    destination=app;
    if (!NSApp) { fp_finish_install(0); return; }
    // terminate: runs a nested loop for NSTerminateLater. Leave the main
    // dispatch queue first so the delegate's queued reply can run there.
    [NSTimer scheduledTimerWithTimeInterval:0 repeats:NO block:^(__unused NSTimer *timer){
        if (pending!=job.stage || fp_quit_in_progress()) return;
        [NSApp terminate:nil];
        // Approval exits via WillTerminate. A return without a reply is a veto.
        if (pending==job.stage) fp_finish_install(0);
    }];
}

BOOL fp_install_pending(void) { return preparing!=nil || pending!=nil || fp_quit_in_progress(); }

NSString *fp_install_progress(void) {
    return text(@"Preparing to install the update or quit. Please wait.",
                @"업데이트 설치나 앱 종료를 준비하고 있습니다. 잠시 기다려 주세요.");
}

void fp_prepare_install(NSURL *image, NSDictionary *release, void (^failure)(NSString *)) {
    if (fp_install_pending()) {
        failure(fp_install_progress());
        return;
    }
    NSURL *app=NSBundle.mainBundle.bundleURL;
    NSString *identifier=NSBundle.mainBundle.bundleIdentifier;
    NSString *reason=locationError(app);
    if (reason) { failure(reason); return; }
    NSDictionary *attributes=[fm attributesOfItemAtPath:image.path error:nil];
    fp_stop_watch();
    NSError *error=nil;
    NSURL *dir=[fm URLForDirectory:NSItemReplacementDirectory inDomain:NSUserDomainMask
                 appropriateForURL:app create:YES error:&error];
    NSURL *work=[NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString]];
    if (!dir || ![fm createDirectoryAtURL:work withIntermediateDirectories:NO attributes:@{NSFilePosixPermissions:@0700} error:&error]) {
        if (dir) [fm removeItemAtURL:dir error:nil];
        failure(error.localizedDescription);
        return;
    }
    FPPreparation *job=[FPPreparation new];
    job.work=work;
    job.stage=[dir URLByAppendingPathComponent:@"figma-plus.app"];
    preparing=job;
    dispatch_group_async(job.worker,dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0),^{
        NSString *problem=runPreparation(job,^{
            return prepare(image,release,identifier,job);
        });
        dispatch_async(dispatch_get_main_queue(),^{
            completePreparation(job,app,problem,^(NSString *message){
                rejected=image;
                rejectedAttributes=attributes;
                failure(message);
            });
        });
    });
}

typedef BOOL (^Trash)(NSURL *,NSURL **,NSError **);
static BOOL replaceApp(NSURL *app, NSURL *stage, Trash trash, NSError **error) {
    NSURL *old=nil;
    if (!trash(app,&old,error)) return NO;
    if ([fm moveItemAtURL:stage toURL:app error:error]) return YES;
    NSError *restore=nil;
    if (![fm moveItemAtURL:old toURL:app error:&restore] &&
        ![fm copyItemAtURL:old toURL:app error:nil]) *error=restore;
    return NO;
}

void fp_finish_install(int allow) {

    FPPreparation *job=preparing;
    if (job) {
        job.cancelled=YES;
        if (allow) {
            // The main-queue completion may never run after quit is approved.
            if (!dispatch_group_wait(job.worker,dispatch_time(DISPATCH_TIME_NOW,2*NSEC_PER_SEC))) {
                [fm removeItemAtURL:job.stage.URLByDeletingLastPathComponent error:nil];
            } else {
                // Never race a slow copy. Finish best-effort cleanup after process exit.
                NSTask *helper=[NSTask new];
                helper.executableURL=[NSURL fileURLWithPath:@"/bin/sh"];
                helper.arguments=@[@"-c",(@"while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; "
                    "if [ -d \"$2/mount\" ]; then /bin/rmdir \"$2/mount\" || /usr/bin/hdiutil detach -force \"$2/mount\"; fi; "
                    "/bin/rm -rf \"$3\"; /bin/rm -f \"$2/update.dmg\"; if [ -d \"$2/mount\" ]; then /bin/rmdir \"$2/mount\"; fi; /bin/rmdir \"$2\""),
                    @"cleanup",@(getpid()).stringValue,job.work.path,job.stage.URLByDeletingLastPathComponent.path];
                [helper launchAndReturnError:nil];
            }
        }
    }
    if (!pending) return;
    NSURL *stage=pending, *app=destination;
    pending=destination=nil;
    if (allow) {
        NSError *error=nil;
        NSTask *helper=[NSTask new];
        helper.executableURL=[NSURL fileURLWithPath:@"/bin/sh"];
        helper.arguments=@[@"-c",@"while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open \"$2\"",
                           @"restart",@(getpid()).stringValue,app.path];
        if (![helper launchAndReturnError:&error] ||
            !replaceApp(app,stage,^BOOL(NSURL *url, NSURL **old, NSError **err){
                return [fm trashItemAtURL:url resultingItemURL:old error:err];
            },&error)) {
            [[NSAlert alertWithError:error] runModal];
        }
    }
    [fm removeItemAtURL:stage.URLByDeletingLastPathComponent error:nil];
}

static BOOL candidate(NSURL *url, NSURL *app, NSString *identifier) {
    NSURL *resolved=url.URLByResolvingSymlinksInPath;
    NSArray *parts=resolved.pathComponents;
    if (![resolved.pathExtension isEqual:@"app"] || [resolved.path isEqual:app.URLByResolvingSymlinksInPath.path] ||
        [parts containsObject:@"target"] || [parts containsObject:@".Trash"] || [parts containsObject:@".Trashes"] ||
        [parts containsObject:@"AppTranslocation"] || [resolved.path hasPrefix:@"/Volumes/"]) return NO;
    id currentID=nil, otherID=nil;
    if (![app getResourceValue:&currentID forKey:NSURLFileResourceIdentifierKey error:nil] ||
        ![resolved getResourceValue:&otherID forKey:NSURLFileResourceIdentifierKey error:nil] ||
        [currentID isEqual:otherID]) return NO;
    NSNumber *internal=nil;
    [resolved getResourceValue:&internal forKey:NSURLVolumeIsInternalKey error:nil];
    return internal.boolValue && !onImage(resolved) && [info(resolved)[@"CFBundleIdentifier"] isEqual:identifier];
}

@interface FPCopyButton : NSButton
@property(strong) NSURL *url;
@end
@implementation FPCopyButton
- (void)reveal:(id)sender {
    [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[self.url]];
}
- (void)trash:(id)sender {
    NSError *error=nil;
    if (!candidate(self.url,NSBundle.mainBundle.bundleURL,NSBundle.mainBundle.bundleIdentifier)) return;
    if ([fm trashItemAtURL:self.url resultingItemURL:nil error:&error]) self.enabled=NO;
    else [[NSAlert alertWithError:error] runModal];
}
@end

void fp_show_copies(NSAlert *alert) {
    NSBundle *bundle=NSBundle.mainBundle;
    if (!bundle.bundleIdentifier) return;
    NSStackView *list=[NSStackView stackViewWithViews:@[]];
    list.orientation=NSUserInterfaceLayoutOrientationVertical;
    list.alignment=NSLayoutAttributeLeading;
    for (NSURL *url in [NSWorkspace.sharedWorkspace URLsForApplicationsWithBundleIdentifier:bundle.bundleIdentifier]) {
        if (!candidate(url,bundle.bundleURL,bundle.bundleIdentifier)) continue;
        NSTextField *label=[NSTextField wrappingLabelWithString:
            [text(@"Another copy: ",@"다른 사본: ") stringByAppendingString:url.path]];
        label.preferredMaxLayoutWidth=340;
        FPCopyButton *trash=[FPCopyButton buttonWithTitle:text(@"Move to Trash",@"휴지통으로 이동") target:nil action:@selector(trash:)];
        FPCopyButton *show=[FPCopyButton buttonWithTitle:text(@"Show in Finder",@"Finder에서 보기") target:nil action:@selector(reveal:)];
        trash.target=trash;
        show.target=show;
        trash.url=show.url=url;
        NSStackView *row=[NSStackView stackViewWithViews:@[label,[NSStackView stackViewWithViews:@[trash,show]]]];
        row.orientation=NSUserInterfaceLayoutOrientationVertical;
        [list addArrangedSubview:row];
    }
    if (list.arrangedSubviews.count) {
        list.frameSize=list.fittingSize;
        alert.accessoryView=list;
    }
}
