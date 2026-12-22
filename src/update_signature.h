#import <Foundation/Foundation.h>

// Release feed fields that may enable an in-app installation.
BOOL fp_valid_hash(id hash);
BOOL fp_valid_dmg(id link, id version);
NSData *fp_release_message(NSDictionary *release);
BOOL fp_release_signed_by(NSDictionary *release, NSArray<NSData *> *keys);
BOOL fp_release_signed(NSDictionary *release);
BOOL fp_update_keys_ok(void);
