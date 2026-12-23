#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>
#import "strip.h"
#import "alerts.h"

typedef void (*FPCommand)(const char *, const char *);
static char toolbarKey;

int fp_korean(void) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"];
}

static NSString *local(NSString *en, NSString *ko) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"] ? ko : en;
}

@interface FPDesktop : NSObject
// A tab can move while a menu is open. Keep the original window label.
@property(copy) NSString *source;
@property(strong) FPStrip *strip;
@property(strong) id closeMonitor;
@property(assign) FPCommand send;
@property(weak) NSWindow *window;
@property(strong) NSVisualEffectView *home;
@property(strong) id outsideClick;
@property(strong) NSStackView *list;
@property(strong) NSStackView *crash;
@end

@implementation FPDesktop
- (void)choose:(NSButton *)button {
    NSString *command=button.identifier;
    [self dismiss];
    [self.window makeKeyAndOrderFront:nil];
    if (self.send) self.send(self.source.UTF8String,command.UTF8String);
}
- (void)heading:(NSString *)text {
    NSTextField *heading=[NSTextField labelWithString:text];
    heading.font=[NSFont systemFontOfSize:11 weight:NSFontWeightSemibold];
    heading.textColor=NSColor.secondaryLabelColor;
    [self.list addArrangedSubview:heading];
    [heading.heightAnchor constraintEqualToConstant:24].active=YES;
}
- (void)row:(NSString *)name key:(NSString *)key icon:(NSString *)icon {
    NSButton *button=[NSButton buttonWithTitle:name target:self action:@selector(choose:)];
    button.identifier=key;
    button.toolTip=name;
    button.bordered=NO;
    button.alignment=NSTextAlignmentLeft;
    button.font=[NSFont systemFontOfSize:13 weight:NSFontWeightMedium];
    button.lineBreakMode=NSLineBreakByTruncatingMiddle;
    button.imagePosition=NSImageLeft;
    if (@available(macOS 11.0,*)) {
        button.image=[NSImage imageWithSystemSymbolName:icon accessibilityDescription:nil];
        button.contentTintColor=NSColor.labelColor;
    }
    [self.list addArrangedSubview:button];
    [button.widthAnchor constraintEqualToConstant:310].active=YES;
    [button.heightAnchor constraintEqualToConstant:28].active=YES;
}
- (void)begin {
    self.list=[NSStackView new];
    self.list.orientation=NSUserInterfaceLayoutOrientationVertical;
    self.list.alignment=NSLayoutAttributeLeading;
    self.list.spacing=3;
    self.list.edgeInsets=NSEdgeInsetsMake(10,16,12,16);
    [self row:local(@"Home",@"홈") key:@"files" icon:@"folder"];
    [self row:local(@"Open Copied Link",@"복사한 링크 열기") key:@"paste-link" icon:@"link"];
}
- (void)present {
    NSSize size=self.list.fittingSize;
    self.list.frame=NSMakeRect(0,0,346,size.height);
    NSScrollView *scroll=[[NSScrollView alloc] initWithFrame:NSMakeRect(0,0,346,MIN(450,size.height))];
    scroll.drawsBackground=NO;
    scroll.hasVerticalScroller=YES;
    scroll.documentView=self.list;
    [self.list scrollPoint:NSMakePoint(0,self.list.isFlipped ? 0 : size.height)];
    NSView *container=self.window.contentView;
    CGFloat height=NSHeight(scroll.frame);
    CGFloat y=container.isFlipped ? 44 : NSHeight(container.bounds)-height-44;
    NSRect frame=NSMakeRect(NSWidth(container.bounds)-NSWidth(scroll.frame)-12,y,NSWidth(scroll.frame),height);
    self.home=[[NSVisualEffectView alloc] initWithFrame:frame];
    self.home.material=NSVisualEffectMaterialPopover;
    self.home.blendingMode=NSVisualEffectBlendingModeWithinWindow;
    self.home.state=NSVisualEffectStateActive;
    self.home.wantsLayer=YES;
    self.home.layer.cornerRadius=12;
    self.home.layer.masksToBounds=YES;
    self.home.layer.borderWidth=1;
    self.home.layer.borderColor=NSColor.separatorColor.CGColor;
    self.home.autoresizingMask=NSViewMinXMargin | (container.isFlipped ? NSViewMaxYMargin : NSViewMinYMargin);
    [self.home addSubview:scroll];
    [container addSubview:self.home positioned:NSWindowAbove relativeTo:nil];
    // WebKit may take keyboard focus while loading. Dismiss only on an
    // explicit click outside the panel or Escape.
    __weak FPDesktop *weakSelf=self;
    self.outsideClick=[NSEvent addLocalMonitorForEventsMatchingMask:
        (NSEventMaskLeftMouseDown|NSEventMaskRightMouseDown|NSEventMaskKeyDown)
        handler:^NSEvent *(NSEvent *event) {
            FPDesktop *owner=weakSelf;
            if (!owner.home.superview) return event;
            if (event.type == NSEventTypeKeyDown) {
                if (event.keyCode != 53) return event;
                [owner dismiss];
                return nil;
            }
            if (event.window!=owner.window ||
                !NSPointInRect([owner.home convertPoint:event.locationInWindow fromView:nil],owner.home.bounds))
                [owner dismiss];
            return event;
        }];
}
- (void)dismiss {
    if (self.outsideClick) [NSEvent removeMonitor:self.outsideClick];
    self.outsideClick=nil;
    [self.home removeFromSuperview];
    self.home=nil;
}
- (void)dealloc {
    if (_closeMonitor) [NSEvent removeMonitor:_closeMonitor];
    if (_outsideClick) [NSEvent removeMonitor:_outsideClick];
}
@end

// Keep Tauri's delegate and add only the optional Dock menu callback.
static FPCommand dockCommand;
@interface FPDock : NSObject
@end
@implementation FPDock
+ (void)choose:(NSMenuItem *)sender {
    NSString *command=sender.representedObject;
    if (dockCommand) dockCommand("",command.UTF8String);
}
+ (void)newWindow:(id)sender { if (dockCommand) dockCommand("","new-window"); }
@end
extern void fp_populate_dock(void *menu,const char *hosts);

// Return the UTF-8 prefix length, reserving one character for the ellipsis.
size_t fp_dock_prefix(const unsigned char *bytes, size_t length) {
    @autoreleasepool {
        NSString *title = [[NSString alloc] initWithBytes:bytes length:length
                                                encoding:NSUTF8StringEncoding];
        NSUInteger end = 0, prefix = 0;
        for (NSUInteger count = 0; count < 60; count++) {
            if (end >= title.length) return length;
            prefix = end;
            end = NSMaxRange([title rangeOfComposedCharacterSequenceAtIndex:end]);
        }
        if (end == title.length) return length;
        return [[title substringToIndex:prefix] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    }
}

void *fp_dock_row(void *raw,const char *title,const char *command,size_t swatch,
                  int checked,int indent,int submenu,int separator) {
    NSMenu *menu=(__bridge NSMenu *)raw;
    if (separator) [menu addItem:NSMenuItem.separatorItem];
    NSMenuItem *item=[menu addItemWithTitle:[NSString stringWithUTF8String:title]
        action:command ? @selector(choose:) : NULL keyEquivalent:@""];
    if (command) {
        item.target=FPDock.class;
        item.representedObject=[NSString stringWithUTF8String:command];
    } else if (submenu) {
        item.submenu=[[NSMenu alloc] initWithTitle:item.title];
    } else {
        item.enabled=NO;
    }
    if (swatch) item.image=tabSwatch(swatch);
    if (checked) item.state=NSControlStateValueOn;
    item.indentationLevel=indent;
    return (__bridge void *)item.submenu;
}

static NSMenu *dockMenu(id delegate,SEL selector,NSApplication *app) {
    (void)delegate; (void)selector; (void)app;
    NSMenu *menu=[NSMenu new];
    NSMenuItem *item=[menu addItemWithTitle:local(@"New window",@"새로운 창")
        action:@selector(newWindow:) keyEquivalent:@""];
    item.target=FPDock.class;
    NSMutableArray *hosts=[NSMutableArray array];
    for (NSWindow *window in app.orderedWindows) {
        FPDesktop *desktop=objc_getAssociatedObject(window,&toolbarKey);
        if (desktop.source) [hosts addObject:desktop.source];
    }
    fp_populate_dock((__bridge void *)menu,[hosts componentsJoinedByString:@"\n"].UTF8String);
    return menu;
}

int fp_check_dock(void) {
    NSMenu *menu=[NSApp.delegate applicationDockMenu:NSApp];
    if (menu.numberOfItems<4) return 0;
    NSMenuItem *first=[menu itemAtIndex:0];
    if (![first.title isEqual:local(@"New window",@"새로운 창")] ||
        first.action!=@selector(newWindow:) || ![menu itemAtIndex:1].isSeparatorItem) return 0;
    for (NSInteger i=2;i<=3;i++) {
        NSMenuItem *window=[menu itemAtIndex:i];
        NSMenu *tabs=window.submenu;
        if (tabs.numberOfItems!=2 || ![window.title isEqual:@"Tab 1"] ||
            [tabs itemAtIndex:0].state!=NSControlStateValueOn ||
            [tabs itemAtIndex:1].state!=NSControlStateValueOff ||
            ![[tabs itemAtIndex:1].title isEqual:@"Tab 2"]) return 0;
    }
    return 1;
}

// Both windows are borrowed from Tauri on the main thread.
void fp_cascade(void *raw,void *source) {
    NSWindow *window=(__bridge NSWindow *)raw;
    NSRect frame=[(__bridge NSWindow *)source frame];
    NSPoint next=[window cascadeTopLeftFromPoint:NSMakePoint(NSMinX(frame),NSMaxY(frame))];
    [window cascadeTopLeftFromPoint:next];
}

// AppKit owns NSApp. Activate it on the main thread after unhiding it.
void fp_activate(void) {
    if (@available(macOS 14.0, *)) [NSApp activate];
    else [NSApp activateIgnoringOtherApps:YES];
}

// Rust lends the URL for this synchronous main-thread call.
int fp_share(const char *url,int browser) {
    NSString *text=url ? [NSString stringWithUTF8String:url] : nil;
    if (!text) return 0;
    if (browser) {
        NSURL *link=[NSURL URLWithString:text];
        return link && [NSWorkspace.sharedWorkspace openURL:link];
    }
    NSPasteboard *board=NSPasteboard.generalPasteboard;
    [board clearContents];
    return [board setString:text forType:NSPasteboardTypeString];
}

// Borrow the window and copy its label on the main thread. Callbacks are static.
void fp_install(void *raw,const char *source,int (*flags)(const char *),FPCommand send) {
    if (!dockCommand && NSApp.delegate) {
        dockCommand=send;
        class_addMethod(object_getClass(NSApp.delegate),@selector(applicationDockMenu:),(IMP)dockMenu,"@@:@");
    }
    NSWindow *window=(__bridge NSWindow *)raw;
    FPDesktop *desktop=[FPDesktop new];
    desktop.source=[NSString stringWithUTF8String:source];
    desktop.window=window;
    desktop.send=send;
    objc_setAssociatedObject(window,&toolbarKey,desktop,OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    window.tabbingMode=NSWindowTabbingModeDisallowed;
    window.titleVisibility=NSWindowTitleHidden;
    window.titlebarAppearsTransparent=YES;
    NSView *container=window.contentView;
    CGFloat y=container.isFlipped ? 0 : NSHeight(container.bounds)-38;
    desktop.strip=[[FPStrip alloc] initWithFrame:NSMakeRect(0,y,NSWidth(container.bounds),38)];
    desktop.strip.flags=flags;
    desktop.strip.autoresizingMask=NSViewWidthSizable | (container.isFlipped ? NSViewMaxYMargin : NSViewMinYMargin);
    __weak FPDesktop *weakDesktop=desktop;
    desktop.strip.invoke=^(NSString *cmd){
        FPDesktop *d=weakDesktop;
        if (!d) return;
        if (![cmd isEqual:@"overview"]) [d dismiss];
        if (d.send) d.send(d.source.UTF8String,cmd.UTF8String);
    };
    [container addSubview:desktop.strip];
    desktop.closeMonitor=[NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^NSEvent *(NSEvent *event){
        FPDesktop *d=weakDesktop;
        if (d && event.window==d.window && (event.modifierFlags & (NSEventModifierFlagCommand|NSEventModifierFlagOption|NSEventModifierFlagShift|NSEventModifierFlagControl))==NSEventModifierFlagCommand){
            NSString *key = event.charactersIgnoringModifiers.lowercaseString;
            if (![key isEqual:@"w"]) return event;
            d.strip.invoke(@"close-tab");
            return nil;
        }
        return event;
    }];
}

static FPDesktop *controller(void *raw) {
    return objc_getAssociatedObject((__bridge NSWindow *)raw,&toolbarKey);
}

// A Figma window with a tab strip, as fp_install set up. What's New stays
// above these only, never above Tab Memory History or a panel.
BOOL fp_is_tab_window(NSWindow *window) {
    return window && objc_getAssociatedObject(window,&toolbarKey)!=nil;
}

void fp_defer_wake(void *raw,const char *key) {
    __weak FPDesktop *desktop=controller(raw);
    NSString *command=[@"wake-selected/" stringByAppendingString:[NSString stringWithUTF8String:key]];
    // Default-mode timers wait for AppKit to finish tracking the button or drag.
    [NSTimer scheduledTimerWithTimeInterval:0.25 repeats:NO block:^(__unused NSTimer *timer) {
        FPDesktop *d=desktop;
        if (d.window.isKeyWindow && d.send) d.send(d.source.UTF8String,command.UTF8String);
    }];
}

void fp_update(void *raw,const char *idStr,const char *title,const char *alias,const char *icon,const char *ram,uint8_t warning,int active){
    FPDesktop *d=controller(raw);
    NSString *key=[NSString stringWithUTF8String:idStr];
    [d.strip update:key title:[NSString stringWithUTF8String:title]
               alias:alias ? [NSString stringWithUTF8String:alias] : nil icon:[NSString stringWithUTF8String:icon]
                 ram:ram ? [NSString stringWithUTF8String:ram] : nil warning:warning active:active];
}
void fp_groups(void *raw,const char *data,const char *focus) {
    [controller(raw).strip applyGroups:[NSString stringWithUTF8String:data] edit:[NSString stringWithUTF8String:focus]];
}
void fp_remove(void *raw,const char *key){
    [controller(raw).strip remove:[NSString stringWithUTF8String:key]];
}
// Borrow the window on the main thread while inspecting its menus.
int fp_check_group(void *raw,const char **lastClose) {
    FPStrip *strip=controller(raw).strip;
    return strip ? [strip checkGroup:lastClose] : 1;
}
int fp_check_menus(void *raw) {
    NSMenu *tabs=[NSApp.mainMenu itemWithTitle:@"Tabs"].submenu;
    NSInteger index=[tabs indexOfItemWithTitle:local(@"RAM Warning",@"RAM 경고")];
    return index>0 && index==[tabs indexOfItemWithTitle:@"Memory Limit…"]+1 &&
        [tabs itemAtIndex:index].submenu.numberOfItems==5 && [controller(raw).strip checkMenus];
}
int fp_check_strip(void *raw,NSUInteger count,NSUInteger measured){
    return [controller(raw).strip checkCount:count measured:measured];
}
int fp_begin_home(void *raw) {
    FPDesktop *desktop=controller(raw);
    if (!desktop) return 0;
    if (desktop.home.superview) { [desktop dismiss]; return 0; }

    [desktop begin];
    return 1;
}
void fp_row(void *raw,int group,const char *name,const char *key) {
    FPDesktop *desktop=controller(raw);
    if (!name) {
        NSArray *headings=@[local(@"Pinned",@"고정한 탭"),local(@"Open Tabs",@"열린 탭"),local(@"Recently Closed",@"최근 닫은 문서"),local(@"Work Sets",@"작업 세트")];
        [desktop heading:headings[group]];
    } else {
        NSArray *icons=@[@"pin.fill",@"rectangle.on.rectangle",@"clock",@"square.stack"];
        [desktop row:[NSString stringWithUTF8String:name] key:[NSString stringWithUTF8String:key] icon:icons[group]];
    }
}
void fp_show_home(void *raw) { [controller(raw) present]; }
int fp_check_home(void *raw) {
    FPDesktop *d=controller(raw);
    NSLog(@"Home rows=%lu shown=%d visible=%d height=%g attached=%d", (unsigned long)d.list.arrangedSubviews.count,!d.home.hidden,d.window.visible, NSHeight(d.home.frame),d.home.window==d.window);
    NSView *hit=[d.window.contentView hitTest:[d.home convertPoint:NSMakePoint(140,50) toView:d.window.contentView.superview]];
    if (![hit isDescendantOf:d.home]) return 0;
    return d.strip.window==d.window && d.list.arrangedSubviews.count>=5 && !d.home.hidden && NSHeight(d.home.frame)>100 && d.home.window==d.window;
}


// Skip unloaded tab placeholders and never traverse to a different origin.
void fp_history(void *raw, int forward) {
    WKWebView *web=(__bridge WKWebView *)raw;
    WKBackForwardList *history=web.backForwardList;
    NSInteger delta=forward ? 1 : -1;
    for (NSInteger offset=delta; ; offset+=delta) {
        WKBackForwardListItem *item=[history itemAtIndex:offset];
        if (!item) { NSBeep(); return; }
        if ([item.URL.absoluteString isEqualToString:@"about:blank"]) continue;
        NSURL *url=item.URL;
        if ([url.scheme isEqualToString:@"https"] &&
            ([url.host isEqualToString:@"www.figma.com"] || [url.host isEqualToString:@"figma.com"]) &&
            (!url.port || url.port.integerValue==443) && !url.user && !url.password) {
            [web goToBackForwardListItem:item];
        } else NSBeep();
        return;
    }
}

// Only read the pasteboard supplied for an explicit macOS Services action.
@interface FPLinkService : NSObject
@property(assign) int (*openLink)(const char *);
@end
@implementation FPLinkService
- (void)openFigmaLink:(NSPasteboard *)board userData:(NSString *)data error:(NSString **)error {
    NSString *text=[board stringForType:NSPasteboardTypeURL] ?: [board stringForType:NSPasteboardTypeString];
    if (!self.openLink(text.UTF8String) && error)
        *error=local(@"Select a Figma document or Files link.",@"Figma 문서 또는 파일 탐색 링크를 선택하세요.");
}
@end

void fp_install_service(int (*openLink)(const char *)) {
    static FPLinkService *provider;
    provider=[FPLinkService new];
    provider.openLink=openLink;
    NSApp.servicesProvider=provider;
}

char *fp_uuid(void) {
    return strdup(NSUUID.UUID.UUIDString.UTF8String);
}

// Always leave the WKDownloadDelegate stack before presenting any sheets.
void fp_later(void *context, void (*run)(void *)) {
    dispatch_async(dispatch_get_main_queue(), ^{ run(context); });
}

// Main queue only. A closed parent may never deliver the panel completion.
static NSMutableDictionary<NSNumber *, void (^)(void)> *cancelSaves;

void fp_cancel_save(uint64_t ticket) {
    void (^cancel)(void)=cancelSaves[@(ticket)];
    if (cancel) cancel();
}

static NSString *formatName(NSString *name, NSString *ext, BOOL webp) {
    if ([ext.lowercaseString isEqualToString:@"zip"]) return name;
    if (!name.length) return @"";
    NSString *suffix=name.pathExtension.lowercaseString;
    BOOL image=[@[@"png",@"jpg",@"jpeg"] containsObject:suffix];
    BOOL converted=[name.lowercaseString hasSuffix:@".webp"];
    if (webp ? converted : image) return name;
    if (webp ? image : converted)
        name=[name substringToIndex:name.length-(webp ? suffix.length+1 : 5)];
    NSString *dot=[name hasSuffix:@"."] ? @"" : @".";
    return [name stringByAppendingFormat:@"%@%@",dot,webp ? @"webp" : ext];
}

int fp_check_format_names(void) {
    @autoreleasepool {
        return [formatName(@"",@"jpg",YES) isEqualToString:@""] &&
            [formatName(@"foo.",@"png",YES) isEqualToString:@"foo.webp"] &&
            [formatName(@"photo.WEBP",@"png",YES) isEqualToString:@"photo.WEBP"] &&
            [formatName(@"icon.v2",@"png",YES) isEqualToString:@"icon.v2.webp"] &&
            [formatName(@"a.JpEg",@"jpg",YES) isEqualToString:@"a.webp"] &&
            [formatName(@"a.JPG",@"jpeg",YES) isEqualToString:@"a.webp"] &&
            [formatName(@"a.jpeg",@"jpg",NO) isEqualToString:@"a.jpeg"] &&
            [formatName(formatName(@"a.jpeg",@"jpeg",YES),@"jpeg",NO) isEqualToString:@"a.jpeg"];
    }
}

@interface FPExportFormat : NSPopUpButton
@property(weak) NSSavePanel *panel;
@property(copy) NSString *original;
@end

@implementation FPExportFormat
- (void)changeFormat:(id)sender {
    self.panel.nameFieldStringValue=formatName(self.panel.nameFieldStringValue,self.original,
                                                self.indexOfSelectedItem==1);
}
@end

static FPExportFormat *formatPopup(NSString *ext) {
    FPExportFormat *popup=[[FPExportFormat alloc] initWithFrame:NSZeroRect pullsDown:NO];
    popup.original=ext;
    BOOL png=[ext.lowercaseString isEqualToString:@"png"];
    [popup addItemWithTitle:[ext.lowercaseString isEqualToString:@"zip"] ?
                                  local(@"Original (ZIP)",@"원본(ZIP)") :
                                  png ? local(@"Original (PNG)",@"원본(PNG)") :
                                  local(@"Original (JPEG)",@"원본(JPEG)")];
    [popup addItemWithTitle:@"WebP"];
    popup.target=popup;
    popup.action=@selector(changeFormat:);
    [popup sizeToFit];
    return popup;
}

int fp_check_format(void) {
    FPExportFormat *popup=formatPopup(@"PNG");
    FPExportFormat *zip=formatPopup(@"ZiP");
    return zip.numberOfItems==2 && [zip.lastItem.title isEqualToString:@"WebP"] &&
        [[zip itemAtIndex:0].title isEqualToString:local(@"Original (ZIP)",@"원본(ZIP)")] &&
        [formatName(@"edited.ZIP",@"ZiP",YES) isEqualToString:@"edited.ZIP"] &&
        [formatName(@"edited.v2",@"zip",NO) isEqualToString:@"edited.v2"] &&
        popup.numberOfItems==2 && [popup.lastItem.title isEqualToString:@"WebP"] &&
        [formatName(@"edited.v2.PNG",@"PNG",YES) isEqualToString:@"edited.v2.webp"] &&
        [formatName(@"edited.v2.webp",@"PNG",NO) isEqualToString:@"edited.v2.PNG"] &&
        [formatName(@"edited",@"jpeg",YES) isEqualToString:@"edited.webp"];
}

void fp_save(uint64_t ticket, void *raw, const char *directory, const char *name,
             const char *extension, int webp, void *context, void (*reply)(void *, const char *, int)) {
    NSWindow *window=(__bridge NSWindow *)raw;
    NSSavePanel *panel=NSSavePanel.savePanel;
    panel.directoryURL=[NSURL fileURLWithPath:[NSString stringWithUTF8String:directory] isDirectory:YES];
    panel.nameFieldStringValue=[NSString stringWithUTF8String:name];
    panel.canCreateDirectories=YES;
    panel.extensionHidden=NO;
    FPExportFormat *popup=nil;
    if (extension) {
        popup=formatPopup([NSString stringWithUTF8String:extension]);
        popup.panel=panel;
        [popup selectItemAtIndex:webp ? 1 : 0];
        NSTextField *label=[NSTextField labelWithString:local(@"Format:",@"형식:")];
        popup.accessibilityTitleUIElement=label;
        NSStackView *row=[NSStackView stackViewWithViews:@[label,popup]];
        row.orientation=NSUserInterfaceLayoutOrientationHorizontal;
        row.alignment=NSLayoutAttributeCenterY;
        row.edgeInsets=NSEdgeInsetsMake(6,12,6,12);
        [row setFrameSize:row.fittingSize];
        panel.accessoryView=row;
    }
    if (!cancelSaves) cancelSaves=[NSMutableDictionary new];
    // Only the first completion may consume the Rust box, even if cancel reenters.
    __weak NSSavePanel *weakPanel=panel;
    void (^finish)(NSModalResponse)=^(NSModalResponse result) {
        if (!cancelSaves[@(ticket)]) return;
        NSURL *url=result==NSModalResponseOK ? weakPanel.URL : nil;
        [cancelSaves removeObjectForKey:@(ticket)];
        reply(context, url.fileURL ? url.path.UTF8String : NULL, popup.indexOfSelectedItem==1);
    };
    cancelSaves[@(ticket)]=^{
        finish(NSModalResponseCancel);
        [panel cancel:nil];
    };
    if (window) [panel beginSheetModalForWindow:window completionHandler:finish];
    else [panel beginWithCompletionHandler:finish];
}

void fp_zip_saved(void *raw, int count) {
    NSWindow *window=(__bridge NSWindow *)raw;
    NSAlert *alert=[NSAlert new];
    alert.messageText=local(@"ZIP saved",@"ZIP 파일을 저장했습니다");
    if (count<0)
        alert.informativeText=local(@"Couldn’t process the ZIP. The original was saved.",
                                    @"ZIP 파일을 처리할 수 없어 원본으로 저장했습니다.");
    else if (!count)
        alert.informativeText=local(@"The ZIP contained no PNG or JPEG files, so it was saved unchanged.",
                                    @"PNG나 JPEG 파일이 없어 ZIP 파일을 그대로 저장했습니다.");
    else
        alert.informativeText=[NSString stringWithFormat:
            local(count==1 ? @"%d image couldn’t be converted to WebP and was saved unchanged." :
                             @"%d images couldn’t be converted to WebP and were saved unchanged.",
                  @"이미지 %d개를 WebP로 변환하지 못해 원본으로 저장했습니다."),count];
    if (window) [alert beginSheetModalForWindow:window completionHandler:nil];
    else [alert runModal];
}

void fp_export_failed(void *raw, int reason) {
    NSWindow *window=(__bridge NSWindow *)raw;
    NSAlert *alert=[NSAlert new];
    alert.messageText=local(@"Export failed",@"내보내지 못했습니다");
    alert.informativeText=reason==1
        ? local(@"The tab closed before the export finished.",@"내보내기가 끝나기 전에 탭 연결이 끊겼습니다.")
        : local(@"Check the destination folder and try again.",@"저장할 폴더를 확인한 뒤 다시 시도하세요.");
    if (reason>=2) {
        alert.messageText=local(@"Couldn’t convert to WebP",@"WebP로 변환하지 못했습니다");
        if (reason==2)
            alert.informativeText=local(@"Width and height must each be 16,383 pixels or less.",
                                        @"가로와 세로가 각각 16,383픽셀 이하여야 합니다.");
        else if (reason==5)
            alert.informativeText=local(@"Animated images can’t be converted to WebP.",
                                        @"움직이는 이미지는 WebP로 변환하지 않습니다.");
        else if (reason==3)
            alert.informativeText=local(@"Couldn’t read the image.",@"이미지를 읽지 못했습니다.");
        else
            alert.informativeText=local(@"Couldn’t encode the image.",@"이미지를 압축하지 못했습니다.");
    }
    if (window) [alert beginSheetModalForWindow:window completionHandler:nil];
    else [alert runModal];
}

void fp_crash_screen(void *raw, int show) {
    FPDesktop *d=controller(raw);
    [d.crash removeFromSuperview];
    d.crash=nil;
    if (!show) return;
    [d dismiss];
    NSTextField *title=[NSTextField labelWithString:local(@"Something went wrong",@"문제가 발생했습니다")];
    title.font=[NSFont boldSystemFontOfSize:24];
    NSImageView *icon=[NSImageView new];
    if (@available(macOS 11,*))
        icon.image=[NSImage imageWithSystemSymbolName:@"exclamationmark.triangle" accessibilityDescription:nil];
    icon.imageScaling=NSImageScaleProportionallyUpOrDown;
    [icon.widthAnchor constraintEqualToConstant:26].active=YES;
    [icon.heightAnchor constraintEqualToConstant:26].active=YES;
    NSStackView *heading=[NSStackView stackViewWithViews:@[icon,title]];
    NSTextField *body=[NSTextField labelWithString:local(@"Reloading Figma may fix this.",@"Figma를 다시 불러오면 해결될 수 있습니다.")];
    NSTextField *reason=[NSTextField labelWithString:local(@"Reason: crashed",@"원인: 충돌")];
    body.font=reason.font=[NSFont systemFontOfSize:13];
    reason.textColor=NSColor.secondaryLabelColor;
    NSButton *reload=[NSButton buttonWithTitle:local(@"Reload",@"다시 불러오기") target:d action:@selector(choose:)];
    NSButton *close=[NSButton buttonWithTitle:local(@"Close tab",@"탭 닫기") target:d action:@selector(choose:)];
    reload.identifier=@"reload-crashed";
    close.identifier=@"close-crashed";
    NSStackView *buttons=[NSStackView stackViewWithViews:@[reload,close]];
    NSStackView *box=[NSStackView stackViewWithViews:@[heading,body,reason,buttons]];
    box.orientation=NSUserInterfaceLayoutOrientationVertical;
    box.alignment=NSLayoutAttributeCenterX;
    box.spacing=12;
    box.translatesAutoresizingMaskIntoConstraints=NO;
    NSView *container=d.window.contentView;
    [container addSubview:box];
    [NSLayoutConstraint activateConstraints:@[
        [box.widthAnchor constraintEqualToConstant:400],
        [box.centerXAnchor constraintEqualToAnchor:container.centerXAnchor],
        [box.centerYAnchor constraintEqualToAnchor:container.centerYAnchor constant:container.isFlipped ? 19 : -19]
    ]];
    d.crash=box;
    [d.window makeFirstResponder:reload];
}

int fp_check_crash(void *raw) {
    FPDesktop *d=controller(raw);
    return d.crash && d.crash.window==d.window && !d.crash.hidden && NSHeight(d.crash.frame)>0;
}

// Return an owned copy so the caller need not retain the alert or its field.
char *fp_workset_dialog(const char *title,const char *button,const char *initial) {
    FPAlert *alert=[FPAlert new];
    alert.messageText=[NSString stringWithUTF8String:title];
    if (!button) {
        [alert addButtonWithTitle:local(@"OK",@"확인")];
        [alert runModal];
        return NULL;
    }
    NSString *action=[NSString stringWithUTF8String:button];
    NSString *cancel=local(@"Cancel",@"취소");
    [alert addButtonWithTitle:initial ? action : cancel].keyEquivalent=@"\r";
    [alert addButtonWithTitle:initial ? cancel : action].keyEquivalent=initial ? @"\e" : @"";
    alert.dismissIndex=initial ? 1 : 0;
    alert.window.defaultButtonCell=alert.buttons.firstObject.cell;
    NSTextField *field=nil;
    if (initial) {
        field=[[NSTextField alloc] initWithFrame:NSMakeRect(0,0,240,24)];
        field.usesSingleLineMode=YES;
        field.font=[NSFont menuFontOfSize:0];
        field.accessibilityLabel=alert.messageText;
        field.stringValue=[NSString stringWithUTF8String:initial];
        alert.accessoryView=field;
        alert.window.initialFirstResponder=field;
        [field selectText:nil];
    }
    NSModalResponse choice=[alert runModal];
    if (choice!=(initial ? NSAlertFirstButtonReturn : NSAlertSecondButtonReturn)) return NULL;
    return strdup(initial ? field.stringValue.UTF8String : "");
}
