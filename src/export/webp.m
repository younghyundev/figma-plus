#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>

// The caller borrows straight RGBA and the optional profile only during consume.
typedef int (*Consume)(void *, const uint8_t *, int, int, const uint8_t *, size_t);

static CGContextRef bitmapIn(CGColorSpaceRef space, size_t width, size_t height) {
    // Use 16-bit components to avoid rounding away RGB under partial alpha.
    return CGBitmapContextCreate(NULL,width,height,16,width*8,space,
        kCGBitmapByteOrder16Host | (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
}

static CGContextRef makeBitmap(CGColorSpaceRef space, size_t width, size_t height,
                               NSData **profile, BOOL supportsOutput) {
    CGColorSpaceRef srgb=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef bitmap=NULL;
    *profile=nil;
    if (space && CGColorSpaceGetModel(space)==kCGColorSpaceModelRGB && !CFEqual(space,srgb)) {
        NSData *icc=CFBridgingRelease(CGColorSpaceCopyICCData(space));
        if (supportsOutput && icc.length)
            bitmap=bitmapIn(space,width,height);
        if (bitmap) *profile=icc;
        else NSLog(@"WebP: cannot render with the source ICC profile, converting to sRGB");
    }
    if (!bitmap) bitmap=bitmapIn(srgb,width,height);
    CGColorSpaceRelease(srgb);
    return bitmap;
}

int fp_check_webp_fallback(void) {
    @autoreleasepool {
        CGColorSpaceRef p3=CGColorSpaceCreateWithName(kCGColorSpaceDisplayP3);
        NSData *profile=nil;
        CGContextRef bitmap=makeBitmap(p3,1,1,&profile,NO);
        CGColorSpaceRef srgb=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        BOOL ok=p3 && bitmap && !profile && CFEqual(CGBitmapContextGetColorSpace(bitmap),srgb);
        if (bitmap) CGContextRelease(bitmap);
        CGColorSpaceRelease(srgb);
        CGColorSpaceRelease(p3);
        return ok;
    }
}

// EXIF coordinates use a top-left origin. Quartz bitmap coordinates start at bottom left.
static CGAffineTransform orientationTransform(unsigned orientation, CGFloat w, CGFloat h) {
    switch (orientation) {
        case 2: return CGAffineTransformMake(-1,0,0,1,w,0);
        case 3: return CGAffineTransformMake(-1,0,0,-1,w,h);
        case 4: return CGAffineTransformMake(1,0,0,-1,0,h);
        case 5: return CGAffineTransformMake(0,-1,-1,0,h,w);
        case 6: return CGAffineTransformMake(0,-1,1,0,0,w);
        case 7: return CGAffineTransformMake(0,1,1,0,0,0);
        case 8: return CGAffineTransformMake(0,1,-1,0,h,0);
        default: return CGAffineTransformIdentity;
    }
}

static int draw(CGImageSourceRef source, CGContextRef *bitmap, NSData **profile) {
    if (CGImageSourceGetCount(source)>1) return 5;
    NSDictionary *props=CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source,0,NULL));
    unsigned orientation=[props[(__bridge NSString *)kCGImagePropertyOrientation] unsignedIntValue];
    BOOL swap=orientation>=5 && orientation<=8;
    // Both axes have the same limit, so reject oversized headers before decoding.
    if ([props[(__bridge NSString *)kCGImagePropertyPixelWidth] unsignedLongValue]>16383 ||
        [props[(__bridge NSString *)kCGImagePropertyPixelHeight] unsignedLongValue]>16383) return 2;
    CGImageRef image=CGImageSourceCreateImageAtIndex(source,0,NULL);
    if (!image) return 3;
    size_t w=CGImageGetWidth(image), h=CGImageGetHeight(image);
    size_t width=swap ? h : w, height=swap ? w : h;
    int result=3;
    if (width>16383 || height>16383) {
        result=2;
    } else {
        CGColorSpaceRef space=CGImageGetColorSpace(image);
        if (space && CGColorSpaceGetModel(space)==kCGColorSpaceModelIndexed)
            space=CGColorSpaceGetBaseColorSpace(space);
        *bitmap=makeBitmap(space,width,height,profile,space && CGColorSpaceSupportsOutput(space));
        if (*bitmap) {
            CGContextSetBlendMode(*bitmap,kCGBlendModeCopy);
            CGContextConcatCTM(*bitmap,orientationTransform(orientation,w,h));
            CGContextDrawImage(*bitmap,CGRectMake(0,0,w,h),image);
            if (CGImageSourceGetStatusAtIndex(source,0)==kCGImageStatusComplete) result=0;
        }
    }
    CGImageRelease(image);
    return result;
}

static int render(CGContextRef bitmap, NSData *profile, void *context, Consume consume) {
    size_t width=CGBitmapContextGetWidth(bitmap), height=CGBitmapContextGetHeight(bitmap);
    uint16_t *pixels=CGBitmapContextGetData(bitmap);
    uint8_t *rgba=(void *)pixels;
    for (size_t i=0;i<width*height*4;i+=4) {
        unsigned a=pixels[i+3];
        for (int c=0;c<3;c++)
            rgba[i+c]=a ? MIN(255u,(pixels[i+c]*255u+a/2)/a) : 0;
        rgba[i+3]=(a+128)/257;
    }
    return consume(context,rgba,(int)width,(int)height,profile.bytes,profile.length);
}

static int decode(CGImageSourceRef source, void *context, Consume consume) {
    if (!source) return 3;
    CGContextRef bitmap=NULL;
    NSData *profile=nil;
    int result=draw(source,&bitmap,&profile);
    CFRelease(source);
    if (!result) result=render(bitmap,profile,context,consume);
    if (bitmap) CGContextRelease(bitmap);
    return result;
}

int fp_decode_bytes(const uint8_t *bytes, size_t len, void *context, Consume consume) {
    @autoreleasepool {
        CFDataRef data=CFDataCreateWithBytesNoCopy(NULL,bytes,len,kCFAllocatorNull);
        if (!data) return 3;
        CGImageSourceRef source=CGImageSourceCreateWithData(data,NULL);
        CFRelease(data);
        return decode(source,context,consume);
    }
}

int fp_decode(const char *path, void *context, Consume consume) {
    @autoreleasepool {
        NSURL *url=[NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
        CGImageSourceRef source=CGImageSourceCreateWithURL((__bridge CFURLRef)url,NULL);
        return decode(source,context,consume);
    }
}
