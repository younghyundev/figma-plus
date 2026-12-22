#import <fcntl.h>
#import <sys/clonefile.h>
#import <sys/stat.h>
#import <unistd.h>
#import "update_download.h"
#import "self_update.h"

#define files NSFileManager.defaultManager
static NSString *const base=@"https://github.com/younghyundev/figma-plus/releases";
static const NSUInteger imageLimit=200*1024*1024;

// latest/download/latest.json redirects to the tagged feed on github.com, and
// release files are served from GitHub's asset hosts with signed queries.
static BOOL permitted(NSURL *url) {
    if (![url.scheme isEqual:@"https"] || url.user || url.password || url.port || url.fragment) return NO;
    if ([url.host isEqual:@"github.com"])
        return [url.absoluteString rangeOfString:
            @"^https://github[.]com/younghyundev/figma-plus/releases/download/v[0-9]+[.][0-9]+[.][0-9]+/latest[.]json\\z"
            options:NSRegularExpressionSearch].location==0;
    return [url.host isEqual:@"release-assets.githubusercontent.com"] ||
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
            // Remove the name only while it is the file we locked.
            int fd=open(url.fileSystemRepresentation,O_RDONLY|O_EXLOCK|O_NONBLOCK|O_NOFOLLOW|O_CLOEXEC);
            struct stat held, named;
            if (fd>=0) {
                if (!fstat(fd,&held) && !lstat(url.fileSystemRepresentation,&named) &&
                    held.st_dev==named.st_dev && held.st_ino==named.st_ino) unlink(url.fileSystemRepresentation);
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
@property(nonatomic) int fd;
@property(nonatomic,strong) NSMutableData *data;
@property(nonatomic,copy) NSString *problem, *tag;
@property(nonatomic,copy) void (^done)(NSData *,NSString *);
@end

@implementation FPTransfer
- (instancetype)init {
    if ((self=[super init])) _fd=-1;
    return self;
}

- (void)start:(NSURL *)url {
    BOOL image=self.fd>=0;
    NSURLSessionConfiguration *config=NSURLSessionConfiguration.ephemeralSessionConfiguration;
    config.HTTPCookieStorage=nil;
    config.HTTPShouldSetCookies=NO;
    config.URLCredentialStorage=nil;
    config.URLCache=nil;
    config.HTTPAdditionalHeaders=@{@"User-Agent":@"figma-plus"};
    config.requestCachePolicy=NSURLRequestReloadIgnoringLocalCacheData;
    config.timeoutIntervalForRequest=15;
    config.timeoutIntervalForResource=image ? 600 : 15;
    self.limit=image ? imageLimit : 65536;
    if (!image) self.data=[NSMutableData data];
    NSURLSession *session=[NSURLSession sessionWithConfiguration:config delegate:self delegateQueue:nil];
    [[session dataTaskWithURL:url] resume];
    [session finishTasksAndInvalidate];
}

- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task
    willPerformHTTPRedirection:(NSHTTPURLResponse *)response newRequest:(NSURLRequest *)request
    completionHandler:(void (^)(NSURLRequest *))completion {
    NSURL *url=request.URL;
    if (!permitted(url)) { completion(nil); return; }
    // The tag that latest/download/latest.json resolved to, e.g. 1.2.3.
    if ([url.host isEqual:@"github.com"]) {
        NSArray *parts=url.pathComponents;
        self.tag=[parts[parts.count-2] substringFromIndex:1];
    }
    completion(request);
}

- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task
    didReceiveResponse:(NSURLResponse *)response completionHandler:(void (^)(NSURLSessionResponseDisposition))completion {
    NSInteger code=[(NSHTTPURLResponse *)response statusCode];
    if (code!=200) self.problem=[NSString stringWithFormat:@"HTTP %ld",(long)code];
    else if (response.expectedContentLength>(int64_t)self.limit)
        self.problem=fp_update_text(@"The file is too large.",@"파일이 너무 큽니다.");
    completion(self.problem ? NSURLSessionResponseCancel : NSURLSessionResponseAllow);
}

// Write through the descriptor created with O_EXCL. Reopening the path could
// follow a link that replaced the temporary file.
static BOOL writeAll(int fd, NSData *data) {
    __block BOOL ok=YES;
    [data enumerateByteRangesUsingBlock:^(const void *bytes, NSRange range, BOOL *stop) {
        for (NSUInteger offset=0;offset<range.length;) {
            ssize_t written=write(fd,(const uint8_t *)bytes+offset,range.length-offset);
            if (written>0) offset+=written;
            else if (written<0 && errno==EINTR) continue;
            else { ok=NO; *stop=YES; return; }
        }
    }];
    return ok;
}

- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task didReceiveData:(NSData *)data {
    if (data.length>self.limit-self.count) {
        self.problem=fp_update_text(@"The file is too large.",@"파일이 너무 큽니다.");
        [task cancel];
        return;
    }
    self.count+=data.length;
    if (self.fd<0) [self.data appendData:data];
    else if (!writeAll(self.fd,data)) {
        self.problem=fp_update_text(@"Couldn’t save the update.",@"업데이트를 저장하지 못했습니다.");
        [task cancel];
    }
}

- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task didCompleteWithError:(NSError *)error {
    self.done(self.data,self.problem ?: error.localizedDescription);
}
@end

void fp_fetch_feed(void (^done)(NSData *,NSString *,NSString *)) {
    FPTransfer *transfer=[FPTransfer new];
    __weak FPTransfer *weak=transfer;
    transfer.done=^(NSData *data,NSString *problem){
        NSString *tag=weak.tag;
        dispatch_async(dispatch_get_main_queue(),^{ done(data,tag,problem); });
    };
    [transfer start:[NSURL URLWithString:[base stringByAppendingString:@"/latest/download/latest.json"]]];
}

static BOOL sameFile(const struct stat *a, const struct stat *b) {
    return a->st_dev==b->st_dev && a->st_ino==b->st_ino;
}

// Removes a name only while it still refers to the expected file.
static void unlinkIfSame(NSURL *url, const struct stat *expected) {
    struct stat now;
    if (!lstat(url.fileSystemRepresentation,&now) && sameFile(&now,expected)) unlink(url.fileSystemRepresentation);
}

// Creates target from the open file: an APFS clone, or a copy elsewhere.
static BOOL copyDescriptor(int fd, const char *target) {
    if (!fclonefileat(fd,AT_FDCWD,target,0)) return YES;
    if (errno!=ENOTSUP && errno!=EXDEV) return NO;
    int out=open(target,O_CREAT|O_EXCL|O_WRONLY|O_NOFOLLOW|O_CLOEXEC,0600);
    if (out<0) return NO;
    uint8_t bytes[65536];
    off_t offset=0;
    ssize_t n;
    BOOL ok=YES;
    while (ok && (n=pread(fd,bytes,sizeof bytes,offset))!=0) {
        if (n<0) { ok=errno==EINTR; continue; }
        ok=writeAll(out,[NSData dataWithBytesNoCopy:bytes length:n freeWhenDone:NO]);
        offset+=n;
    }
    ok=ok && !fsync(out);
    close(out);
    return ok;
}

// The cache file is made from the descriptor this process wrote and hashed,
// never from whatever the temporary name points to, and is checked again
// through its own descriptor. Only our own temporary file is removed.
static NSURL *publishImage(int fd, NSURL *temp, NSURL *target, NSString *hash, NSString *problem) {
    struct stat opened, copied;
    if (fstat(fd,&opened)) return nil;
    NSURL *image=nil;
    if (!problem && S_ISREG(opened.st_mode) && opened.st_size>0 && (uint64_t)opened.st_size<=imageLimit &&
        [fp_descriptor_digest(fd) isEqual:hash] && copyDescriptor(fd,target.fileSystemRepresentation)) {
        int check=open(target.fileSystemRepresentation,O_RDONLY|O_NOFOLLOW|O_CLOEXEC);
        if (check>=0) {
            BOOL known=!fstat(check,&copied);
            if (known && S_ISREG(copied.st_mode) && copied.st_size==opened.st_size &&
                [fp_descriptor_digest(check) isEqual:hash]) image=target;
            else if (known) unlinkIfSame(target,&copied);
            close(check);
        }
    }
    unlinkIfSame(temp,&opened);
    if (image) prune(target.URLByDeletingLastPathComponent,nil,target);
    return image;
}

static FPTransfer *imageTransfer(NSURL *target, NSString *hash, void (^done)(NSURL *)) {
    NSString *name=[@"figma-plus-part-" stringByAppendingString:NSUUID.UUID.UUIDString];
    NSURL *temp=[target.URLByDeletingLastPathComponent URLByAppendingPathComponent:name];
    int fd=open(temp.fileSystemRepresentation,O_CREAT|O_EXCL|O_RDWR|O_EXLOCK|O_NOFOLLOW|O_CLOEXEC,0600);
    if (fd<0) {
        dispatch_async(dispatch_get_main_queue(),^{ done(nil); });
        return nil;
    }
    FPTransfer *transfer=[FPTransfer new];
    transfer.fd=fd;
    transfer.done=^(__unused NSData *data,NSString *problem){
        dispatch_async(cacheQueue(),^{
            NSURL *image=publishImage(fd,temp,target,hash,problem);
            close(fd);
            dispatch_async(dispatch_get_main_queue(),^{ done(image); });
        });
    };
    return transfer;
}

// The signature is checked before any request, including for a cached file.
void fp_fetch_image(NSDictionary *release, void (^done)(NSURL *)) {
    dispatch_async(cacheQueue(),^{
        if (!fp_release_signed(release)) {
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
