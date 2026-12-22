#import <Foundation/Foundation.h>

BOOL fp_valid_dmg(id link, NSString *version);
void fp_fetch_feed(void (^done)(NSData *,NSString *));
void fp_clean_updates(NSString *installed);
void fp_fetch_image(NSDictionary *release, void (^done)(NSURL *));
