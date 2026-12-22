#import "update_signature.h"
#import <Security/Security.h>

// Update signing keys as ANSI X9.63 P-256 points (04 || X || Y), the form
// SecKeyCreateWithData accepts. The release key lives in the release Mac's
// Secure Enclave; tools/setup_update_signer.sh prints its public key. To
// rotate, add the new key first and keep the old one until installed apps
// that only know the old key have updated. release.sh requires this list to
// equal ~/.config/figma-plus/trusted-update-keys on the release Mac.
static NSString *const updateKeys[]={
    @"04774f3802dfbd661aaa68628b190ffc9f40c67251d005ff6669cb7cde51be382355f8bb0d484640e45f6792f4c73e9d2a50119550174cd062d6c450885d6380a9",
};

static NSString *const releases=@"https://github.com/younghyundev/figma-plus/releases";

BOOL fp_valid_hash(id hash) {
    return [hash isKindOfClass:NSString.class] && [hash length]==64 &&
        [hash rangeOfCharacterFromSet:[NSCharacterSet characterSetWithCharactersInString:@"0123456789abcdef"].invertedSet].location==NSNotFound;
}

BOOL fp_valid_dmg(id link, id version) {
    if (![link isKindOfClass:NSString.class] || ![version isKindOfClass:NSString.class] ||
        [version rangeOfString:@"^[0-9]+[.][0-9]+[.][0-9]+\\z" options:NSRegularExpressionSearch].location!=0) return NO;
    return [link isEqual:[NSString stringWithFormat:@"%@/download/v%@/figma-plus-%@-universal.dmg",releases,version,version]];
}

// The exact signed bytes. release.sh writes the same five lines. The release
// page is signed too, and must be the tag page of the signed version.
NSData *fp_release_message(NSDictionary *release) {
    if (![release isKindOfClass:NSDictionary.class]) return nil;
    id version=release[@"version"], hash=release[@"sha256"], link=release[@"dmg"], page=release[@"url"];
    if (!fp_valid_dmg(link,version) || !fp_valid_hash(hash) ||
        ![page isEqual:[NSString stringWithFormat:@"%@/tag/v%@",releases,version]]) return nil;
    return [[NSString stringWithFormat:@"figma-plus-update-v2\n%@\n%@\n%@\n%@\n",version,hash,link,page]
        dataUsingEncoding:NSUTF8StringEncoding];
}

static NSData *bytes(NSString *hex) {
    NSMutableData *data=[NSMutableData dataWithCapacity:hex.length/2];
    for (NSUInteger i=0;i+1<hex.length;i+=2) {
        unsigned value=0;
        if (![[NSScanner scannerWithString:[hex substringWithRange:NSMakeRange(i,2)]] scanHexInt:&value]) return nil;
        uint8_t byte=value;
        [data appendBytes:&byte length:1];
    }
    return data;
}

static SecKeyRef publicKey(NSData *point) {
    if (point.length!=65 || ((const uint8_t *)point.bytes)[0]!=4) return NULL;
    NSDictionary *attributes=@{(id)kSecAttrKeyType:(id)kSecAttrKeyTypeECSECPrimeRandom,
                               (id)kSecAttrKeyClass:(id)kSecAttrKeyClassPublic,
                               (id)kSecAttrKeySizeInBits:@256};
    return SecKeyCreateWithData((__bridge CFDataRef)point,(__bridge CFDictionaryRef)attributes,NULL);
}

static NSArray<NSData *> *builtInKeys(void) {
    static NSArray<NSData *> *keys;
    static dispatch_once_t once;
    dispatch_once(&once,^{
        NSMutableArray *list=[NSMutableArray array];
        for (size_t i=0;i<sizeof updateKeys/sizeof *updateKeys;i++) {
            NSData *key=bytes(updateKeys[i]);
            if (key) [list addObject:key];
        }
        keys=[list copy];
    });
    return keys;
}

// Standalone tests define FP_TRUSTED_KEYS to supply their own key pair.
#ifndef FP_TRUSTED_KEYS
#define FP_TRUSTED_KEYS builtInKeys
#endif

// P-256 ECDSA with SHA-256 over fp_release_message, DER encoded in base64.
BOOL fp_release_signed_by(NSDictionary *release, NSArray<NSData *> *keys) {
    NSData *message=fp_release_message(release);
    if (!message) return NO;
    id text=release[@"signature"];
    if (![text isKindOfClass:NSString.class] || [text length]>128) return NO;
    NSData *signature=[[NSData alloc] initWithBase64EncodedString:text options:0];
    if (signature.length<8 || signature.length>72) return NO;
    for (NSData *point in keys) {
        SecKeyRef key=publicKey(point);
        if (!key) continue;
        BOOL valid=SecKeyVerifySignature(key,kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
            (__bridge CFDataRef)message,(__bridge CFDataRef)signature,NULL);
        CFRelease(key);
        if (valid) return YES;
    }
    return NO;
}

BOOL fp_release_signed(NSDictionary *release) {
    return fp_release_signed_by(release,FP_TRUSTED_KEYS());
}

BOOL fp_update_keys_ok(void) {
    NSArray<NSData *> *keys=builtInKeys();
    if (keys.count!=sizeof updateKeys/sizeof *updateKeys || !keys.count) return NO;
    for (NSData *point in keys) {
        SecKeyRef key=publicKey(point);
        if (!key) return NO;
        CFRelease(key);
    }
    return YES;
}
