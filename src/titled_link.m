#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>

@interface FPTitleMenu : NSObject <NSMenuDelegate>
@property(nonatomic) int (*visible)(void);
@property(nonatomic,strong) NSMenuItem *plain, *titled;
@end
@implementation FPTitleMenu
- (void)menuNeedsUpdate:(NSMenu *)menu {
    self.plain.hidden = self.titled.hidden = !self.visible();
}
@end

int fp_title_menu(int (*visible)(void)) {
    NSMenu *menu = [NSApp.mainMenu itemWithTitle:@"Tabs"].submenu;
    NSMenuItem *plain = [menu itemWithTitle:@"Copy Link"];
    NSMenuItem *titled = [menu itemWithTitle:@"Copy Link with Title"];
    if (!plain || !titled || [menu.delegate respondsToSelector:@selector(menuNeedsUpdate:)] || [menu indexOfItem:titled] != [menu indexOfItem:plain]+1 ||
        titled.keyEquivalent.length) return 0;
    static FPTitleMenu *owner;
    owner = [FPTitleMenu new];
    owner.visible = visible;
    owner.plain = plain;
    owner.titled = titled;
    if ([NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"]) {
        plain.title = @"링크 복사";
        titled.title = @"제목과 함께 링크 복사";
    }
    // Muda uses an empty delegate as an ID marker. Leave the main menu delegate intact.
    menu.delegate = owner;
    [owner menuNeedsUpdate:menu];
    return 1;
}

static NSString *clean(NSString *value) {
    NSArray *parts = [value componentsSeparatedByCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    NSMutableArray *words = [NSMutableArray array];
    for (NSString *part in parts) if (part.length) [words addObject:part];
    return [words componentsJoinedByString:@" "];
}

static NSString *linkTitle(NSString *caption, NSString *layer) {
    NSString *file = clean(caption);
    if ([file hasPrefix:@"★ "]) file = [file substringFromIndex:2];
    for (NSString *suffix in @[@" – Figma", @" - Figma", @" | Figma"]) {
        if ([file hasSuffix:suffix]) {
            file = [file substringToIndex:file.length-suffix.length];
            break;
        }
    }
    if (!file.length) file = @"Figma";
    NSString *name = clean(layer);
    NSString *title = name.length ? [NSString stringWithFormat:@"%@ – %@",file,name] : file;
    if (title.length <= 200) return title;
    __block NSUInteger count = 0, end = 0;
    [title enumerateSubstringsInRange:NSMakeRange(0,title.length)
        options:NSStringEnumerationByComposedCharacterSequences
        usingBlock:^(__unused NSString *s, NSRange range, __unused NSRange enclosing, BOOL *stop) {
            end = NSMaxRange(range);
            *stop = ++count == 200;
        }];
    return clean([title substringToIndex:end]);
}

static NSString *html(NSString *s) {
    NSMutableString *out = [s mutableCopy];
    for (NSArray *pair in @[@[@"&",@"&amp;"],@[@"<",@"&lt;"],@[@">",@"&gt;"],@[@"\"",@"&quot;"],@[@"'",@"&#39;"]])
        [out replaceOccurrencesOfString:pair[0] withString:pair[1] options:0 range:NSMakeRange(0,out.length)];
    return out;
}

static NSString *markdown(NSString *title, NSString *address) {
    NSMutableString *label = [title mutableCopy];
    for (NSString *c in @[@"\\",@"[",@"]"])
        [label replaceOccurrencesOfString:c withString:[@"\\" stringByAppendingString:c]
            options:0 range:NSMakeRange(0,label.length)];
    NSMutableString *url = [address mutableCopy];
    for (NSArray *pair in @[@[@"(",@"%28"],@[@")",@"%29"],@[@" ",@"%20"],@[@"\\",@"%5C"]])
        [url replaceOccurrencesOfString:pair[0] withString:pair[1] options:0 range:NSMakeRange(0,url.length)];
    return [NSString stringWithFormat:@"[%@](%@)",label,url];
}

static BOOL writeTitle(NSPasteboard *board, NSString *title, NSString *url) {
    NSString *anchor = [NSString stringWithFormat:@"<a href=\"%@\">%@</a>",html(url),html(title)];
    NSAttributedString *link = [[NSAttributedString alloc] initWithString:title
        attributes:@{NSLinkAttributeName:url}];
    NSData *rtf = [link RTFFromRange:NSMakeRange(0,link.length) documentAttributes:@{}];
    NSPasteboardItem *item = [NSPasteboardItem new];
    if (!rtf || ![item setString:anchor forType:NSPasteboardTypeHTML] ||
        ![item setData:rtf forType:NSPasteboardTypeRTF] ||
        ![item setString:markdown(title,url) forType:NSPasteboardTypeString]) return NO;
    [board clearContents];
    return [board writeObjects:@[item]];
}

// Copy borrowed strings before returning. Both completions run on the main queue.
void fp_copy_title(void *raw, const char *address, const char *caption, const char *script) {
    WKWebView *web = (__bridge WKWebView *)raw;
    NSString *url = @(address), *file = @(caption);
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    NSInteger change = board.changeCount;
    static NSUInteger latest;
    NSUInteger request = ++latest;
    __block BOOL done = NO;
    void (^finish)(NSString *) = ^(NSString *layer) {
        if (done || request != latest || board.changeCount != change) return;
        done = YES;
        if (!writeTitle(board,linkTitle(file,layer),url)) NSBeep();
    };
    if (!web || !script) { finish(nil); return; }
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW,300*NSEC_PER_MSEC),dispatch_get_main_queue(),^{ finish(nil); });
    NSURL *page = web.URL;
    [web evaluateJavaScript:@(script) inFrame:nil inContentWorld:WKContentWorld.defaultClientWorld
        completionHandler:^(id result, NSError *error) {
            finish(!error && [page isEqual:web.URL] && [result isKindOfClass:NSString.class] ? result : nil);
        }];
}
