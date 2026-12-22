#import <fcntl.h>
#import <unistd.h>
#import "update_download.h"
#import "self_update.h"

#define files NSFileManager.defaultManager
static NSString *const base=@"https://github.com/younghyundev/figma-plus/releases";
static const NSUInteger imageLimit=200*1024*1024;

BOOL fp_valid_dmg(id link, NSString *version) {
    if (![link isKindOfClass:NSString.class] ||
        [version rangeOfString:@"^[0-9]+[.][0-9]+[.][0-9]+\\z" options:NSRegularExpressionSearch].location!=0) return NO;
    return [link isEqual:[NSString stringWithFormat:@"%@/download/v%@/figma-plus-%@-universal.dmg",base,version,version]];
}

static BOOL permitted(NSURL *url) {
    if (![url.scheme isEqual:@"https"] || url.user || url.password || url.port) return NO;
    return ([url.absoluteString hasPrefix:[base stringByAppendingString:@"/download/"]] &&
            [url.path rangeOfString:@"/download/v[0-9]+[.][0-9]+[.][0-9]+/latest[.]json\\z"
                            options:NSRegularExpressionSearch].location!=NSNotFound &&
            ![url.pathComponents containsObject:@".."]) ||
        [url.host isEqual:@"release-assets.githubusercontent.com"] ||
        [url.host isEqual:@"objects.githubusercontent.com"];
}

static NSURL *folder(void) {
    NSURL *root=[files URLsForDirectory:NSCachesDirectory inDomains:NSUserDomainMask].firstObject;
    return [root URLByAppendingPathComponent:@"dev.younghyun.canvaspreview/Updates" isDirectory:YES];
}

static void prune(NSURL *dir, NSString *installed, NSURL *keep) {
    if (![[files attributesOfItemAtPath:dir.path error:nil].fileType isEqual:NSFileTypeDirectory]) return;
    NSURL *newest=keep;
    NSString *best=installed;
    for (NSURL *url in [files contentsOfDirectoryAtURL:dir includingPropertiesForKeys:nil options:0 error:nil]) {
        NSString *name=url.lastPathComponent;
        if (![[files attributesOfItemAtPath:url.path error:nil].fileType isEqual:NSFileTypeRegular]) continue;
        if ([name hasPrefix:@"figma-plus-part-"] &&
            [[NSUUID alloc] initWithUUIDString:[name substringFromIndex:@"figma-plus-part-".length]]) {
            // A crashed process releases its lock. Never wait for another download.
            int fd=open(url.fileSystemRepresentation,O_RDONLY|O_EXLOCK|O_NONBLOCK|O_NOFOLLOW|O_CLOEXEC);
            if (fd>=0) {
                unlink(url.fileSystemRepresentation);
                close(fd);
            }
            continue;
        }
        if ([name rangeOfString:@"^figma-plus-[0-9]+[.][0-9]+[.][0-9]+-universal[.]dmg\\z"
                        options:NSRegularExpressionSearch].location!=0) continue;
        if ([name isEqual:keep.lastPathComponent]) continue;
        NSString *version=[name componentsSeparatedByString:@"-"][2];
        NSURL *discard=url;
        if (!keep && [version compare:best options:NSNumericSearch]==NSOrderedDescending) {
            best=version;
            discard=newest;
            newest=url;
            if (!discard) continue;
        }
        [files removeItemAtURL:discard error:nil];
    }
}

static dispatch_queue_t cacheQueue(void) {
    static dispatch_queue_t queue;
    static dispatch_once_t once;
    dispatch_once(&once,^{ queue=dispatch_queue_create("figma-plus.updates",DISPATCH_QUEUE_SERIAL); });
    return queue;
}

void fp_clean_updates(NSString *installed) {
    dispatch_async(cacheQueue(),^{ prune(folder(),installed,nil); });
}

static BOOL verified(NSURL *url, NSString *hash) {
    NSDictionary *a=[files attributesOfItemAtPath:url.path error:nil];
    return [a.fileType isEqual:NSFileTypeRegular] && a.fileSize && a.fileSize<=imageLimit &&
        [fp_image_digest(url) isEqual:hash];
}

// Each ephemeral session owns a single transfer on its serial delegate queue.
@interface FPTransfer : NSObject <NSURLSessionDataDelegate>
@property(nonatomic) NSUInteger count, limit;
@property(nonatomic,strong) NSMutableData *data;
@property(nonatomic,strong) NSOutputStream *stream;
@property(nonatomic,copy) NSString *problem;
@property(nonatomic,copy) void (^done)(NSData *,NSString *);
@end

@implementation FPTransfer
- (void)start:(NSURL *)url {
    NSURLSessionConfiguration *config=NSURLSessionConfiguration.ephemeralSessionConfiguration;
    config.HTTPCookieStorage=nil;
    config.HTTPShouldSetCookies=NO;
    config.URLCredentialStorage=nil;
    config.URLCache=nil;
    config.HTTPAdditionalHeaders=@{@"User-Agent":@"figma-plus"};
    config.requestCachePolicy=NSURLRequestReloadIgnoringLocalCacheData;
    config.timeoutIntervalForRequest=15;
    config.timeoutIntervalForResource=self.stream ? 600 : 15;
    self.limit=self.stream ? imageLimit : 65536;
    if (!self.stream) self.data=[NSMutableData data];
    NSURLSession *session=[NSURLSession sessionWithConfiguration:config delegate:self delegateQueue:nil];
    [[session dataTaskWithURL:url] resume];
    [session finishTasksAndInvalidate];
}

- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task
    willPerformHTTPRedirection:(NSHTTPURLResponse *)response newRequest:(NSURLRequest *)request
    completionHandler:(void (^)(NSURLRequest *))completion {
    completion(permitted(request.URL) ? request : nil);
}

- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task
    didReceiveResponse:(NSURLResponse *)response completionHandler:(void (^)(NSURLSessionResponseDisposition))completion {
    NSInteger code=[(NSHTTPURLResponse *)response statusCode];
    if (code!=200) self.problem=[NSString stringWithFormat:@"HTTP %ld",(long)code];
    else if (response.expectedContentLength>(int64_t)self.limit)
        self.problem=fp_update_text(@"The file is too large.",@"파일이 너무 큽니다.");
    if (!self.problem) [self.stream open];
    completion(self.problem ? NSURLSessionResponseCancel : NSURLSessionResponseAllow);
}

- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task didReceiveData:(NSData *)data {
    if (data.length>self.limit-self.count) {
        self.problem=fp_update_text(@"The file is too large.",@"파일이 너무 큽니다.");
        [task cancel];
        return;
    }
    self.count+=data.length;
    if (self.stream) {
        const uint8_t *bytes=data.bytes;
        for (NSUInteger offset=0;offset<data.length;) {
            NSInteger written=[self.stream write:bytes+offset maxLength:data.length-offset];
            if (written>0) { offset+=written; continue; }
            self.problem=fp_update_text(@"Couldn’t save the update.",@"업데이트를 저장하지 못했습니다.");
            [task cancel];
            return;
        }
    } else [self.data appendData:data];
}

- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task didCompleteWithError:(NSError *)error {
    [self.stream close];
    self.done(self.data,self.problem ?: error.localizedDescription);
}
@end

void fp_fetch_feed(void (^done)(NSData *,NSString *)) {
    FPTransfer *transfer=[FPTransfer new];
    transfer.done=^(NSData *data,NSString *problem){
        dispatch_async(dispatch_get_main_queue(),^{ done(data,problem); });
    };
    [transfer start:[NSURL URLWithString:[base stringByAppendingString:@"/latest/download/latest.json"]]];
}

static NSURL *publishImage(NSURL *temp, NSURL *target, NSString *hash, NSString *problem) {
    if (!problem && verified(temp,hash) &&
        !rename(temp.fileSystemRepresentation,target.fileSystemRepresentation)) {
        prune(target.URLByDeletingLastPathComponent,nil,target);
        return target;
    }
    [files removeItemAtURL:temp error:nil];
    return nil;
}

static FPTransfer *imageTransfer(NSURL *target, NSString *hash, void (^done)(NSURL *)) {
    NSString *name=[@"figma-plus-part-" stringByAppendingString:NSUUID.UUID.UUIDString];
    NSURL *temp=[target.URLByDeletingLastPathComponent URLByAppendingPathComponent:name];
    int fd=open(temp.fileSystemRepresentation,O_CREAT|O_EXCL|O_WRONLY|O_EXLOCK|O_CLOEXEC,0600);
    if (fd<0) {
        dispatch_async(dispatch_get_main_queue(),^{ done(nil); });
        return nil;
    }
    FPTransfer *transfer=[FPTransfer new];
    transfer.stream=[NSOutputStream outputStreamWithURL:temp append:NO];
    transfer.done=^(__unused NSData *data,NSString *problem){
        dispatch_async(cacheQueue(),^{
            NSURL *image=publishImage(temp,target,hash,problem);
            close(fd);
            dispatch_async(dispatch_get_main_queue(),^{ done(image); });
        });
    };
    return transfer;
}

void fp_fetch_image(NSDictionary *release, void (^done)(NSURL *)) {
    dispatch_async(cacheQueue(),^{
        if (!fp_valid_dmg(release[@"dmg"],release[@"version"]) || !fp_valid_hash(release[@"sha256"])) {
            dispatch_async(dispatch_get_main_queue(),^{ done(nil); });
            return;
        }
        NSURL *dir=folder();
        NSString *hash=release[@"sha256"];
        NSURL *url=[NSURL URLWithString:release[@"dmg"]];
        NSURL *target=[dir URLByAppendingPathComponent:url.lastPathComponent];
        if (![files createDirectoryAtURL:dir withIntermediateDirectories:YES attributes:@{NSFilePosixPermissions:@0700} error:nil] ||
            ![[files attributesOfItemAtPath:dir.path error:nil].fileType isEqual:NSFileTypeDirectory]) {
            dispatch_async(dispatch_get_main_queue(),^{ done(nil); });
            return;
        }
        if (verified(target,hash)) {
            prune(dir,nil,target);
            dispatch_async(dispatch_get_main_queue(),^{ done(target); });
            return;
        }
        NSDictionary *existing=[files attributesOfItemAtPath:target.path error:nil];
        if ([existing.fileType isEqual:NSFileTypeRegular]) [files removeItemAtURL:target error:nil];
        [imageTransfer(target,hash,done) start:url];
    });
}
