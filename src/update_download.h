#import <Foundation/Foundation.h>

// done(data, tag the feed redirected to, problem)
void fp_fetch_feed(void (^done)(NSData *,NSString *,NSString *));
void fp_clean_updates(NSString *installed);
void fp_fetch_image(NSDictionary *release, void (^done)(NSURL *));
