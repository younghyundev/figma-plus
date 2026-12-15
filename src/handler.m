#import <AppKit/AppKit.h>
#import <Security/Security.h>

static NSString *label(NSString *english, NSString *korean) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"] ? korean : english;
}

static NSURL *originalApp(void) {
    return [NSWorkspace.sharedWorkspace URLForApplicationWithBundleIdentifier:@"com.figma.Desktop"];
}

int fp_figma_installed(void) {
    return originalApp()!=nil;
}

static NSURL *currentHandler(void) {
    return [NSWorkspace.sharedWorkspace URLForApplicationToOpenURL:
            [NSURL URLWithString:@"figma://design/Example"]];
}

static BOOL sameApp(NSURL *a, NSURL *b) {
    return a && b && [a.URLByResolvingSymlinksInPath.path isEqual:b.URLByResolvingSymlinksInPath.path];
}

// Login callbacks can contain credentials. Verify the installed Figma Desktop
// signature before sending the URL directly to the selected bundle.
static BOOL isOriginal(NSURL *url) {
    if (!url) return NO;
    SecStaticCodeRef code=NULL;
    SecRequirementRef requirement=NULL;
    CFStringRef rule=CFSTR("anchor apple generic and identifier \"com.figma.Desktop\" and certificate leaf[subject.OU] = \"T8RA8NE3B7\"");
    BOOL valid=SecStaticCodeCreateWithPath((__bridge CFURLRef)url, kSecCSDefaultFlags, &code)==errSecSuccess &&
        SecRequirementCreateWithString(rule,kSecCSDefaultFlags,&requirement)==errSecSuccess &&
        SecStaticCodeCheckValidity(code,kSecCSDoNotValidateResources,requirement)==errSecSuccess;
    if (requirement) CFRelease(requirement);
    if (code) CFRelease(code);
    return valid;
}

static void notify(NSString *text) {
    NSAlert *alert=[NSAlert new];
    alert.messageText=text;
    [alert runModal];
}

int fp_forward_to_figma(const char *raw) {
    if (!raw) return 0;
    NSURL *url=[NSURL URLWithString:[NSString stringWithUTF8String:raw]];
    if (![url.scheme isEqual:@"figma"]) return 0;
    NSURL *original=originalApp();
    if (!isOriginal(original)) {
        notify(label(@"Could not verify Figma Desktop. This link was not sent.",
                     @"원본 Figma 앱을 확인할 수 없어 링크를 전달하지 않았습니다."));
        return 1;
    }
    // Never use openURL: here. That would dispatch back to figma-plus.
    [NSWorkspace.sharedWorkspace openURLs:@[url] withApplicationAtURL:original
        configuration:[NSWorkspaceOpenConfiguration configuration]
        completionHandler:^(NSRunningApplication *app, NSError *error) {
            (void)app;
            if (error) dispatch_async(dispatch_get_main_queue(), ^{
                notify(label(@"Could not open the link in Figma Desktop.",@"원본 Figma 앱에서 링크를 열지 못했습니다."));
            });
        }];
    return 1;
}

@interface FPHandlerMenu : NSObject
@property(strong) NSMenuItem *status, *usePlus, *restore;
@property BOOL busy;
@end

@implementation FPHandlerMenu
- (void)refresh {
    NSURL *current=currentHandler(), *original=originalApp(), *ours=NSBundle.mainBundle.bundleURL;
    NSString *name=current.lastPathComponent.stringByDeletingPathExtension ?: label(@"None",@"없음");
    self.status.title=[NSString stringWithFormat:label(@"Default for figma:// — %@",@"기본 Figma 앱 — %@"),name];
    self.status.enabled=NO;
    if (@available(macOS 12.0,*)) {
        self.usePlus.enabled=!self.busy && !sameApp(current,ours) && [ours.pathExtension isEqual:@"app"];
        self.restore.enabled=!self.busy && original && !sameApp(current,original);
    } else {
        self.usePlus.enabled=self.restore.enabled=NO;
    }
}
- (void)refreshMenu:(NSNotification *)note { [self refresh]; }
- (BOOL)validateMenuItem:(NSMenuItem *)item {
    [self refresh];
    return item.enabled;
}

- (void)choose:(NSMenuItem *)item {
    if (self.busy) return;
    if (@available(macOS 12.0,*)) {
        BOOL restore=item==self.restore;
        NSURL *target=restore ? originalApp() : NSBundle.mainBundle.bundleURL;
        if (!target || (restore && !isOriginal(target))) {
            notify(label(@"Could not verify Figma Desktop.",@"원본 Figma 앱을 확인할 수 없습니다."));
            return;
        }
        self.busy=YES;
        [self refresh];
        [NSWorkspace.sharedWorkspace setDefaultApplicationAtURL:target toOpenURLsWithScheme:@"figma"
            completionHandler:^(NSError *error) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    self.busy=NO;
                    [self refresh];
                    if (!sameApp(currentHandler(),target) && error.code!=NSUserCancelledError)
                        notify(label(@"The default Figma app could not be changed.",@"기본 Figma 앱을 변경하지 못했습니다."));
                });
            }];
    }
}
@end

int fp_link_menu(void) {
    static FPHandlerMenu *handler;
    NSMenu *menu=NSApp.mainMenu.itemArray.firstObject.submenu;
    if (!menu || !menu.numberOfItems) return 0;
    if (handler && handler.status.menu==menu) return 1;
    handler=[FPHandlerMenu new];
    handler.status=[[NSMenuItem alloc] initWithTitle:@"" action:nil keyEquivalent:@""];
    handler.usePlus=[[NSMenuItem alloc] initWithTitle:label(@"Make figma-plus the Default Figma App",@"figma-plus를 기본 Figma 앱으로 설정")
        action:@selector(choose:) keyEquivalent:@""];
    handler.restore=[[NSMenuItem alloc] initWithTitle:label(@"Restore Figma Desktop as Default",@"원본 Figma 앱으로 복원")
        action:@selector(choose:) keyEquivalent:@""];
    handler.usePlus.target=handler;
    handler.restore.target=handler;
    NSInteger index=1;
    [menu insertItem:NSMenuItem.separatorItem atIndex:index++];
    [menu insertItem:handler.usePlus atIndex:index++];
    [menu insertItem:handler.restore atIndex:index++];
    [menu insertItem:handler.status atIndex:index++];
    if (index==menu.numberOfItems || ![menu itemAtIndex:index].separatorItem)
        [menu insertItem:NSMenuItem.separatorItem atIndex:index];
    [NSNotificationCenter.defaultCenter addObserver:handler selector:@selector(refreshMenu:)
        name:NSMenuDidBeginTrackingNotification object:menu];
    [handler refresh];
    if (!handler.usePlus.enabled && !handler.restore.enabled &&
        [NSBundle.mainBundle.bundleURL.pathExtension isEqual:@"app"] && originalApp()) {
        if (@available(macOS 12.0,*)) return 0;
    }
    return handler.status.menu==menu && handler.status.title.length>0;
}
