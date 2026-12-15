#import <AppKit/AppKit.h>

@interface FPStrip : NSView
@property(assign) int (*flags)(const char *);
- (BOOL)checkMenus;
@property(copy) void (^invoke)(NSString *);
- (void)update:(NSString *)key title:(NSString *)title icon:(NSString *)symbol
           ram:(NSString *)ram active:(BOOL)active;
- (void)remove:(NSString *)key;
- (BOOL)checkCount:(NSUInteger)count measured:(NSUInteger)measured;
@end
