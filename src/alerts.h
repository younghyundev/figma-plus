#import <AppKit/AppKit.h>

@interface FPAlert : NSAlert
@property(nonatomic) NSInteger dismissIndex;
- (NSButton *)dismissButtonForEvent:(NSEvent *)event;
- (NSButton *)smokeEscape;
@end

int fp_smoke_updates(void);
