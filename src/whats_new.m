#import <AppKit/AppKit.h>

// What's New: the release notes bundled with this version, shown once after an
// upgrade and from the Help menu. No network is needed.
extern bool fp_whats_new_due(const char *last, const char *current, bool notes, bool usedBefore);
extern bool fp_whats_new_used_before(void);
extern int fp_quit_in_progress(void);

// Standalone tests substitute an in-memory store and a folder of notes.
#ifndef FP_WHATS_NEW_DEFAULTS
#define FP_WHATS_NEW_DEFAULTS NSUserDefaults.standardUserDefaults
#endif
#ifndef FP_WHATS_NEW_BUNDLE
#define FP_WHATS_NEW_BUNDLE NSBundle.mainBundle
#endif
// Headless tests count presentations instead of opening the window.
#ifndef FP_WHATS_NEW_PRESENT
#define FP_WHATS_NEW_PRESENT present
#endif
#ifndef FP_WHATS_NEW_USED_BEFORE
#define FP_WHATS_NEW_USED_BEFORE fp_whats_new_used_before()
#endif

static NSString *const lastVersionKey=@"FPLastLaunchedVersion";
static NSString *const releasePage=@"https://github.com/younghyundev/figma-plus/releases/tag/v";
static NSString *version, *notes;
static NSMenuItem *helpItem;
static NSWindow *window;
static NSTimer *waiting;
// Notes render on the main thread, so they are bounded in bytes and lines.
static const unsigned long long noteLimit=64<<10;
static const NSUInteger noteLines=2000;

static NSString *text(NSString *en, NSString *ko) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"] ? ko : en;
}

static NSString *trimmed(NSString *value) {
    return [value stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
}

static BOOL withinLines(NSData *data) {
    const uint8_t *bytes=data.bytes;
    NSUInteger lines=0, length=data.length;
    for (NSUInteger i=0;i<length;i++)
        if (bytes[i]=='\n' || (bytes[i]=='\r' && (i+1==length || bytes[i+1]!='\n'))) lines++;
    if (length && bytes[length-1]!='\n' && bytes[length-1]!='\r') lines++;
    return lines<=noteLines;
}

// package.sh copies release-notes/<version>.md for this version only. The
// size is checked first, so launch never reads a large file. Larger notes
// count as missing.
static NSString *bundledNotes(NSString *current) {
    NSURL *url=[FP_WHATS_NEW_BUNDLE URLForResource:[@"release-notes-" stringByAppendingString:current]
        withExtension:@"md"];
    NSDictionary *info=[url resourceValuesForKeys:@[NSURLIsRegularFileKey,NSURLFileSizeKey] error:nil];
    if (![info[NSURLIsRegularFileKey] boolValue] || [info[NSURLFileSizeKey] unsignedLongLongValue]>noteLimit) return nil;
    NSData *data=[NSData dataWithContentsOfURL:url options:0 error:nil];
    if (!data || data.length>noteLimit || !withinLines(data)) return nil;
    NSString *string=[[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
    return [string stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet].length ? string : nil;
}

#pragma mark Markdown

static NSFont *noteFont(CGFloat size, NSFontWeight weight, NSUInteger intent) {
    if (intent & NSInlinePresentationIntentStronglyEmphasized) weight=MAX(weight,NSFontWeightBold);
    if (intent & NSInlinePresentationIntentCode) return [NSFont monospacedSystemFontOfSize:size-1 weight:weight];
    NSFont *font=[NSFont systemFontOfSize:size weight:weight];
    if (!(intent & NSInlinePresentationIntentEmphasized)) return font;
    NSFontDescriptor *italic=[font.fontDescriptor fontDescriptorWithSymbolicTraits:
        font.fontDescriptor.symbolicTraits|NSFontDescriptorTraitItalic];
    return [NSFont fontWithDescriptor:italic size:size] ?: font;
}

// Foundation parses inline Markdown into presentation intents, which AppKit
// does not draw. Map them to fonts and keep only HTTPS links.
static NSAttributedString *inlineText(NSString *source, CGFloat size, NSFontWeight weight, NSParagraphStyle *style) {
    NSAttributedStringMarkdownParsingOptions *options=[NSAttributedStringMarkdownParsingOptions new];
    options.interpretedSyntax=NSAttributedStringMarkdownInterpretedSyntaxInlineOnlyPreservingWhitespace;
    options.failurePolicy=NSAttributedStringMarkdownParsingFailureReturnPartiallyParsedIfPossible;
    NSAttributedString *parsed=[[NSAttributedString alloc] initWithMarkdownString:source options:options
        baseURL:nil error:nil];
    NSMutableAttributedString *result=[[NSMutableAttributedString alloc] initWithString:parsed.string ?: source
        attributes:@{NSFontAttributeName:noteFont(size,weight,0),NSForegroundColorAttributeName:NSColor.labelColor,
                     NSParagraphStyleAttributeName:style}];
    [parsed enumerateAttributesInRange:NSMakeRange(0,parsed.length) options:0
        usingBlock:^(NSDictionary *attributes, NSRange range, __unused BOOL *stop){
            NSUInteger intent=[attributes[NSInlinePresentationIntentAttributeName] unsignedIntegerValue];
            if (intent) [result addAttribute:NSFontAttributeName value:noteFont(size,weight,intent) range:range];
            if (intent & NSInlinePresentationIntentStrikethrough)
                [result addAttribute:NSStrikethroughStyleAttributeName value:@(NSUnderlineStyleSingle) range:range];
            NSURL *link=attributes[NSLinkAttributeName];
            if ([link isKindOfClass:NSURL.class] && [link.scheme.lowercaseString isEqual:@"https"] && link.host.length)
                [result addAttribute:NSLinkAttributeName value:link range:range];
        }];
    return result;
}

static void appendBlock(NSMutableAttributedString *out, NSString *source, NSInteger heading, NSString *marker) {
    if (!source.length) return;
    NSMutableParagraphStyle *style=[NSMutableParagraphStyle new];
    style.lineSpacing=2;
    style.paragraphSpacing=marker ? 4 : heading ? 6 : 10;
    style.paragraphSpacingBefore=heading && out.length ? 8 : 0;
    CGFloat size=heading==1 ? 17 : heading==2 ? 15 : 13;
    NSFontWeight weight=heading ? NSFontWeightSemibold : NSFontWeightRegular;
    if (marker) {
        style.headIndent=20;
        style.tabStops=@[[[NSTextTab alloc] initWithTextAlignment:NSTextAlignmentLeft location:20 options:@{}]];
        [out appendAttributedString:[[NSAttributedString alloc] initWithString:[marker stringByAppendingString:@"\t"]
            attributes:@{NSFontAttributeName:noteFont(size,weight,0),
                         NSForegroundColorAttributeName:NSColor.secondaryLabelColor,NSParagraphStyleAttributeName:style}]];
    }
    [out appendAttributedString:inlineText(source,size,weight,style)];
    [out appendAttributedString:[[NSAttributedString alloc] initWithString:@"\n"
        attributes:@{NSFontAttributeName:noteFont(size,weight,0),NSParagraphStyleAttributeName:style}]];
}

static NSString *listMarker(NSString *line, NSString **rest) {
    unichar first=[line characterAtIndex:0];
    if (line.length>2 && (first=='-' || first=='*' || first=='+') && [line characterAtIndex:1]==' ') {
        *rest=trimmed([line substringFromIndex:2]);
        return @"•";
    }
    NSUInteger digits=0;
    while (digits<line.length && digits<9 && [line characterAtIndex:digits]>='0' && [line characterAtIndex:digits]<='9') digits++;
    if (!digits || digits+1>=line.length) return nil;
    unichar end=[line characterAtIndex:digits];
    if ((end!='.' && end!=')') || [line characterAtIndex:digits+1]!=' ') return nil;
    *rest=trimmed([line substringFromIndex:digits+2]);
    return [[line substringToIndex:digits] stringByAppendingString:@"."];
}

static BOOL rule(NSString *line) {
    NSString *bare=[line stringByReplacingOccurrencesOfString:@" " withString:@""];
    return bare.length>=3 && [bare stringByTrimmingCharactersInSet:
        [NSCharacterSet characterSetWithCharactersInString:[bare substringToIndex:1]]].length==0 &&
        [@"-*_" containsString:[bare substringToIndex:1]];
}

// Headings, paragraphs and list items; lines inside a block are joined.
// CRLF and CR become LF first, and a rule such as "- - -" is no list item.
NSAttributedString *fp_render_notes(NSString *markdown) {
    NSMutableAttributedString *out=[NSMutableAttributedString new];
    NSMutableString *pending=nil;
    NSString *marker=nil;
    NSString *unified=[[markdown stringByReplacingOccurrencesOfString:@"\r\n" withString:@"\n"]
        stringByReplacingOccurrencesOfString:@"\r" withString:@"\n"];
    for (NSString *raw in [unified componentsSeparatedByString:@"\n"]) {
        NSString *line=trimmed(raw), *rest=nil;
        BOOL ruled=line.length && rule(line);
        NSInteger hashes=0;
        while (hashes<(NSInteger)line.length && hashes<6 && [line characterAtIndex:hashes]=='#') hashes++;
        BOOL heading=hashes && hashes<(NSInteger)line.length && [line characterAtIndex:hashes]==' ';
        NSString *item=line.length && !heading && !ruled ? listMarker(line,&rest) : nil;
        if (!line.length || heading || item || ruled) {
            appendBlock(out,pending,0,marker);
            pending=nil;
            marker=nil;
        }
        if (heading) appendBlock(out,trimmed([line substringFromIndex:hashes]),hashes,nil);
        else if (item) { pending=[rest mutableCopy]; marker=item; }
        else if (!line.length || ruled) continue;
        else if (pending) [pending appendFormat:@" %@",line];
        else pending=[line mutableCopy];
    }
    appendBlock(out,pending,0,marker);
    if (out.length) [out deleteCharactersInRange:NSMakeRange(out.length-1,1)];
    return out;
}

#pragma mark Window

static BOOL cancelKey(NSEvent *event) {
    NSEventModifierFlags held=NSEventModifierFlagCommand|NSEventModifierFlagOption|
        NSEventModifierFlagControl|NSEventModifierFlagShift;
    return event.type==NSEventTypeKeyDown && [event.charactersIgnoringModifiers isEqual:@"\033"] &&
        !(event.modifierFlags & held);
}

// Return and keypad Enter press OK even while the notes text has focus,
// which would otherwise take them.
static BOOL confirmKey(NSEvent *event) {
    NSEventModifierFlags held=NSEventModifierFlagCommand|NSEventModifierFlagOption|NSEventModifierFlagControl;
    NSString *key=event.charactersIgnoringModifiers;
    return event.type==NSEventTypeKeyDown && ([key isEqual:@"\r"] || [key isEqual:@"\003"]) &&
        !(event.modifierFlags & held);
}

@interface FPWhatsNewWindow : NSWindow
@property(weak) NSButton *confirmButton;
@end
@implementation FPWhatsNewWindow
- (void)sendEvent:(NSEvent *)event {
    if (cancelKey(event)) {
        [self close];
        return;
    }
    if (confirmKey(event) && self.confirmButton.enabled) {
        [self.confirmButton performClick:nil];
        return;
    }
    [super sendEvent:event];
}
@end

@interface FPWhatsNew : NSObject <NSMenuItemValidation>
@end
static FPWhatsNew *controller;

// nil when the notes render to nothing.
static NSWindow *makeWindow(NSString *markdown, NSString *current) {
    NSAttributedString *rendered=fp_render_notes(markdown);
    if (!rendered.length) return nil;
    CGFloat width=480, height=440, bar=56;
    FPWhatsNewWindow *panel=[[FPWhatsNewWindow alloc] initWithContentRect:NSMakeRect(0,0,width,height)
        styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:YES];
    panel.releasedWhenClosed=NO;
    panel.title=[NSString stringWithFormat:text(@"What’s New in figma-plus %@",@"figma-plus %@의 새로운 기능"),current];
    NSScrollView *scroll=[[NSScrollView alloc] initWithFrame:NSMakeRect(0,bar,width,height-bar)];
    scroll.hasVerticalScroller=YES;
    scroll.autohidesScrollers=YES;
    scroll.drawsBackground=NO;
    scroll.borderType=NSNoBorder;
    // A legacy scroller narrows the content area; wrap within it.
    NSSize inner=scroll.contentSize;
    NSTextView *body=[[NSTextView alloc] initWithFrame:NSMakeRect(0,0,inner.width,inner.height)];
    body.identifier=@"notes";
    body.editable=NO;
    body.selectable=YES;
    body.drawsBackground=NO;
    body.textContainerInset=NSMakeSize(18,16);
    body.autoresizingMask=NSViewWidthSizable;
    [body.textStorage setAttributedString:rendered];
    scroll.documentView=body;
    NSBox *line=[[NSBox alloc] initWithFrame:NSMakeRect(0,bar-1,width,1)];
    line.boxType=NSBoxSeparator;
    NSButton *ok=[NSButton buttonWithTitle:text(@"OK",@"확인") target:controller action:@selector(confirm:)];
    ok.identifier=@"ok";
    ok.keyEquivalent=@"\r";
    NSButton *page=[NSButton buttonWithTitle:text(@"Open Release Page",@"릴리즈 페이지 열기")
        target:controller action:@selector(openPage:)];
    page.identifier=@"release-page";
    CGFloat right=width-20;
    for (NSButton *button in @[ok,page]) {
        [button sizeToFit];
        CGFloat w=MAX(NSWidth(button.frame)+12,88);
        button.frame=NSMakeRect(right-w,(bar-NSHeight(button.frame))/2,w,NSHeight(button.frame));
        right-=w+12;
    }
    for (NSView *view in @[scroll,line,page,ok]) [panel.contentView addSubview:view];
    panel.confirmButton=ok;
    panel.initialFirstResponder=body;
    [panel center];
    return panel;
}

static void stopWaiting(void) {
    [waiting invalidate];
    waiting=nil;
}

// YES only once the window is on screen. Notes that render to nothing count
// as missing for this run, and nothing is remembered.
static BOOL present(void) {
    if (!notes) return NO;
    if (!window) window=makeWindow(notes,version);
    if (!window) {
        notes=nil;
        helpItem.enabled=NO;
        stopWaiting();
        return NO;
    }
    [window makeKeyAndOrderFront:nil];
    return window.visible;
}

// Shown once: the version is remembered only after the window appeared, so
// a quit or a failure before that leaves the old version to try again.
static void finishWaiting(void) {
    stopWaiting();
    [FP_WHATS_NEW_DEFAULTS setObject:version forKey:lastVersionKey];
}

@implementation FPWhatsNew
- (BOOL)validateMenuItem:(NSMenuItem *)item { return item!=helpItem || notes!=nil; }
// Opening it from Help first also counts as the launch presentation.
- (void)show:(id)sender {
    if (FP_WHATS_NEW_PRESENT() && waiting) finishWaiting();
}
- (void)confirm:(id)sender { [window close]; }
- (void)openPage:(id)sender {
    [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:[releasePage stringByAppendingString:version]]];
    [window close];
}
@end

// The window never blocks launch. It waits for a visible window and stays
// away from a quit decision, a modal alert or a sheet.
static BOOL readyToPresent(NSArray<NSWindow *> *windows, BOOL modal) {
    if (fp_quit_in_progress() || modal) return NO;
    BOOL visible=NO;
    for (NSWindow *candidate in windows) {
        if (candidate.attachedSheet) return NO;
        if (candidate!=window && candidate.visible && candidate.canBecomeMainWindow) visible=YES;
    }
    return visible;
}

static void presentationTick(NSArray<NSWindow *> *windows, BOOL modal) {
    if (!waiting || !readyToPresent(windows,modal)) return;
    if (FP_WHATS_NEW_PRESENT()) finishWaiting();
}

static void presentWhenReady(void) {
    waiting=[NSTimer timerWithTimeInterval:1 repeats:YES block:^(__unused NSTimer *timer){
        presentationTick(NSApp.windows,NSApp.modalWindow!=nil);
    }];
    // Default mode only, so menus and modal sessions also postpone it.
    [NSRunLoop.mainRunLoop addTimer:waiting forMode:NSDefaultRunLoopMode];
}

// Appended after the existing Help items, which keep their places. muda
// turns off automatic enabling, so the item's state is set directly.
// Isolated runs (smoke, probe) never read or write the remembered version.
void fp_install_whats_new(NSMenu *help, const char *current, BOOL isolated) {
    version=@(current);
    notes=bundledNotes(version);
    controller=[FPWhatsNew new];
    if (help.numberOfItems) [help addItem:NSMenuItem.separatorItem];
    helpItem=[help addItemWithTitle:text(@"What’s New",@"새로운 기능") action:@selector(show:) keyEquivalent:@""];
    helpItem.target=controller;
    helpItem.enabled=notes!=nil;
    if (isolated) return;
    id defaults=FP_WHATS_NEW_DEFAULTS;
    NSString *last=[defaults objectForKey:lastVersionKey];
    if (![last isKindOfClass:NSString.class]) last=nil;
    if (fp_whats_new_due(last.UTF8String,version.UTF8String,notes!=nil,FP_WHATS_NEW_USED_BEFORE)) presentWhenReady();
    else if (![last isEqual:version]) [defaults setObject:version forKey:lastVersionKey];
}

static NSView *find(NSView *root, NSString *identifier) {
    if ([root.identifier isEqual:identifier]) return root;
    for (NSView *child in root.subviews) {
        NSView *match=find(child,identifier);
        if (match) return match;
    }
    return nil;
}

// Help on main holds Troubleshooting alone, first. It stays there.
int fp_smoke_whats_new(void) {
    NSMenu *help=helpItem.menu;
    NSInteger index=[help indexOfItem:helpItem];
    if (!help || index!=help.numberOfItems-1) return 60;
    if (![helpItem.title isEqual:text(@"What’s New",@"새로운 기능")] || helpItem.keyEquivalent.length) return 61;
    if (index!=2 || ![help itemAtIndex:1].separatorItem) return 62;
    NSMenuItem *trouble=[help itemAtIndex:0];
    if (![trouble.title isEqual:text(@"Troubleshooting",@"문제 해결")] || !trouble.submenu) return 63;
    if (helpItem.enabled!=(notes!=nil) || [controller validateMenuItem:helpItem]!=(notes!=nil)) return 64;
    if (waiting || window.visible) return 65;
    NSWindow *sample=makeWindow(@"## Heading\n\n- **One**\n- [Two](https://example.com)",@"99999.0.0");
    NSButton *ok=(NSButton *)find(sample.contentView,@"ok");
    NSButton *page=(NSButton *)find(sample.contentView,@"release-page");
    NSTextView *body=(NSTextView *)find(sample.contentView,@"notes");
    if (![sample.title containsString:@"99999.0.0"] || sample.visible || sample.releasedWhenClosed) return 66;
    if (((FPWhatsNewWindow *)sample).confirmButton!=ok) return 67;
    if (![ok.title isEqual:text(@"OK",@"확인")] || ![ok.keyEquivalent isEqual:@"\r"] ||
        ![page.title isEqual:text(@"Open Release Page",@"릴리즈 페이지 열기")] || page.keyEquivalent.length ||
        NSMinX(page.frame)>=NSMinX(ok.frame) || NSIntersectsRect(page.frame,ok.frame)) return 67;
    if (body.editable || !body.selectable || ![body.string isEqual:@"Heading\n•\tOne\n•\tTwo"] ||
        NSWidth(body.frame)>body.enclosingScrollView.contentSize.width) return 68;
    NSEvent *(^key)(NSString *, NSEventModifierFlags)=^NSEvent *(NSString *character, NSEventModifierFlags flags){
        return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:flags timestamp:0
            windowNumber:0 context:nil characters:character charactersIgnoringModifiers:character isARepeat:NO keyCode:36];
    };
    if (!confirmKey(key(@"\r",0)) || !confirmKey(key(@"\003",0)) || confirmKey(key(@"\r",NSEventModifierFlagCommand)) ||
        confirmKey(key(@"\033",0)) || !cancelKey(key(@"\033",0)) || cancelKey(key(@"\r",0))) return 69;
    return 0;
}

int fp_test_whats_new_markdown(void) {
    @autoreleasepool {
        NSAttributedString *rendered=fp_render_notes(@"# Title\n\nFirst line\ncontinues with **bold** and "
            "[a link](https://example.com).\n\n## Changes\n\n- One `code`\n- Two\n  wrapped\n\n1. Step\n\n---\n"
            "*soft* [bad](javascript:alert(1))\n");
        NSString *s=rendered.string;
        if ([s containsString:@"#"] || [s containsString:@"**"] || [s containsString:@"]("] ||
            [s containsString:@"`"] || [s containsString:@"---"] || [s hasSuffix:@"\n"]) return 1;
        if (![s isEqual:@"Title\nFirst line continues with bold and a link.\nChanges\n•\tOne code\n"
              "•\tTwo wrapped\n1.\tStep\nsoft bad"]) return 2;
        NSFont *(^font)(NSString *)=^NSFont *(NSString *word){
            return [rendered attribute:NSFontAttributeName atIndex:[s rangeOfString:word].location effectiveRange:nil];
        };
        NSFont *plain=font(@"First");
        if (font(@"Title").pointSize<=plain.pointSize || font(@"Changes").pointSize<=plain.pointSize) return 3;
        NSDictionary *traits=[font(@"bold").fontDescriptor objectForKey:NSFontTraitsAttribute];
        if ([traits[NSFontWeightTrait] doubleValue]<NSFontWeightSemibold) return 4;
        if (!(font(@"code").fontDescriptor.symbolicTraits & NSFontDescriptorTraitMonoSpace)) return 5;
        if (!(font(@"soft").fontDescriptor.symbolicTraits & NSFontDescriptorTraitItalic)) return 6;
        NSURL *(^link)(NSString *)=^NSURL *(NSString *word){
            return [rendered attribute:NSLinkAttributeName atIndex:[s rangeOfString:word].location effectiveRange:nil];
        };
        if (![link(@"a link") isEqual:[NSURL URLWithString:@"https://example.com"]] || link(@"bad")) return 7;
        if (![[rendered attribute:NSForegroundColorAttributeName atIndex:0 effectiveRange:nil] isEqual:NSColor.labelColor])
            return 8;
        NSParagraphStyle *item=[rendered attribute:NSParagraphStyleAttributeName
            atIndex:[s rangeOfString:@"Two"].location effectiveRange:nil];
        if (item.headIndent<=0) return 9;
        // CRLF and CR line ends, rules with spaces, and link schemes and hosts.
        NSAttributedString *crlf=fp_render_notes(@"First\r\nline\r\n\r\n- Item\r\n  wrapped\r- - -\r\n"
            "* * *\n_ _ _\n[upper](HTTPS://Example.com/a) [bare](https:foo) [empty](https://) [mail](mailto:a@b.c)");
        if (![crlf.string isEqual:@"First line\n•\tItem wrapped\nupper bare empty mail"]) return 10;
        NSURL *(^at)(NSString *)=^NSURL *(NSString *word){
            return [crlf attribute:NSLinkAttributeName atIndex:[crlf.string rangeOfString:word].location effectiveRange:nil];
        };
        if (![at(@"upper").host isEqual:@"Example.com"] || at(@"bare") || at(@"empty") || at(@"mail")) return 11;
        return 0;
    }
}
