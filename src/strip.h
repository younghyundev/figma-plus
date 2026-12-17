#import <AppKit/AppKit.h>

@interface FPStrip : NSView
@property(strong) NSButton *updateButton;
@property(assign) int (*flags)(const char *);
- (void)applyGroups:(NSString *)data edit:(NSString *)focus;
- (BOOL)checkMenus;
- (int)checkGroup:(const char **)lastClose;
@property(copy) void (^invoke)(NSString *);
- (void)update:(NSString *)key title:(NSString *)title icon:(NSString *)symbol
           ram:(NSString *)ram active:(BOOL)active;
- (void)remove:(NSString *)key;
- (BOOL)checkCount:(NSUInteger)count measured:(NSUInteger)measured;
@end

void fp_register_strip(FPStrip *strip);

@interface FPGroupHeader : NSView <NSTextFieldDelegate>
@property(weak) FPStrip *strip;
@property(copy) NSString *groupID,*name,*firstKey;
@property NSInteger color;
@property BOOL expanded;
- (CGFloat)labelWidth;
- (void)editGroup;
- (void)selectionChanged;
- (void)checkEditorAnchor;
// Only static string literals cross the smoke-test FFI boundary.
@property(assign) const char *lastCloseReason;
- (int)checkEditorWithSelection:(void (^)(void))selectTab;
@end
