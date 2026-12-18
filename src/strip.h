#import <AppKit/AppKit.h>

NSImage *tabSwatch(NSInteger index);
NSArray<NSString *> *fpColorNames(void);
NSColor *fpPalette(NSInteger index, NSInteger shade);

@class FPStrip;
@interface FPStripButton : NSButton
@property(weak) FPStrip *strip;
@end

@class FPGroupHeader;
@interface FPStrip : NSView
@property(strong) NSButton *updateButton;
@property(assign) int (*flags)(const char *);
- (void)clearSelection;
- (BOOL)hoveringGroup:(FPGroupHeader *)header;
- (void)dragHeader:(FPGroupHeader *)header event:(NSEvent *)event grab:(CGFloat)grab finish:(BOOL)finish;
- (void)applyGroups:(NSString *)data edit:(NSString *)focus;
- (BOOL)checkMenus;
- (int)checkGroup:(const char **)lastClose;
@property(copy) void (^invoke)(NSString *);
- (void)update:(NSString *)key title:(NSString *)title icon:(NSString *)symbol
           ram:(NSString *)ram active:(BOOL)active;
- (void)update:(NSString *)key title:(NSString *)title alias:(NSString *)alias icon:(NSString *)symbol
           ram:(NSString *)ram warning:(NSInteger)warning active:(BOOL)active;
- (void)remove:(NSString *)key;
- (BOOL)checkCount:(NSUInteger)count measured:(NSUInteger)measured;
@end

void fp_register_strip(FPStrip *strip);

@interface FPGroupHeader : NSView <NSTextFieldDelegate>
@property(weak) FPStrip *strip;
@property(copy) NSString *groupID,*name,*firstKey;
@property NSInteger color;
@property BOOL expanded,dragging,activeGroup;
- (NSColor *)bandOverlay;
- (CGFloat)labelWidth;
- (void)editGroup;
- (void)selectionChanged;
- (void)checkEditorAnchor;
// Only static string literals cross the smoke-test FFI boundary.
@property(assign) const char *lastCloseReason;
- (int)checkEditorWithSelection:(void (^)(void))selectTab;
@end
