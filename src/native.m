#import <AppKit/AppKit.h>

// The picker retains only the current list of display names. Its result is an
// index into the Rust caller's snapshot, never a URL supplied by web content.
@interface FPTabPicker : NSObject <NSTableViewDataSource, NSTableViewDelegate, NSSearchFieldDelegate>
@property(nonatomic,strong) NSAlert *alert;
@property(nonatomic,strong) NSSearchField *search;
@property(nonatomic,strong) NSTableView *table;
@property(nonatomic,strong) NSMutableArray<NSString *> *names;
@property(nonatomic,strong) NSMutableArray<NSNumber *> *matches;
@end

@implementation FPTabPicker
- (NSInteger)numberOfRowsInTableView:(NSTableView *)table {
    return self.matches.count;
}
- (NSView *)tableView:(NSTableView *)table viewForTableColumn:(NSTableColumn *)column row:(NSInteger)row {
    NSTextField *label = [NSTextField labelWithString:self.names[self.matches[row].integerValue]];
    label.lineBreakMode = NSLineBreakByTruncatingMiddle;
    return label;
}
- (void)selectRow:(NSInteger)row {
    if (row < 0 || row >= (NSInteger)self.matches.count) return;
    [self.table selectRowIndexes:[NSIndexSet indexSetWithIndex:row] byExtendingSelection:NO];
    [self.table scrollRowToVisible:row];
}
- (void)controlTextDidChange:(NSNotification *)notification { [self filter]; }
- (void)filter {
    NSString *query = [self.search.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    [self.matches removeAllObjects];
    for (NSUInteger i = 0; i < self.names.count; ++i) {
        if (!query.length || [self.names[i] localizedStandardContainsString:query]) {
            [self.matches addObject:@(i)];
        }
    }
    [self.table reloadData];
    [self selectRow:0];
    self.alert.buttons.firstObject.enabled = self.matches.count > 0;
    self.alert.informativeText = self.matches.count ? @"↑ ↓   Select     ↩   Switch     esc   Cancel" : @"No matching tabs";
}
- (void)choose:(id)sender {
    if (self.table.selectedRow >= 0) [NSApp stopModalWithCode:NSAlertFirstButtonReturn];
}
- (BOOL)control:(NSControl *)control textView:(NSTextView *)view doCommandBySelector:(SEL)cmd {
    if (cmd == @selector(moveDown:) || cmd == @selector(moveUp:)) {
        [self selectRow:self.table.selectedRow + (cmd == @selector(moveDown:) ? 1 : -1)];
    } else if (cmd == @selector(insertNewline:)) {
        [self choose:nil];
    } else if (cmd == @selector(cancelOperation:)) {
        [NSApp stopModalWithCode:NSAlertSecondButtonReturn];
    } else return NO;
    return YES;
}
- (NSInteger)run:(BOOL)test {
    self.alert = [NSAlert new];
    self.alert.messageText = @"Find Tab";
    [self.alert addButtonWithTitle:@"Switch"];
    [self.alert addButtonWithTitle:@"Cancel"];
    NSView *container = [[NSView alloc] initWithFrame:NSMakeRect(0,0,420,274)];
    self.search = [[NSSearchField alloc] initWithFrame:NSMakeRect(0,246,420,26)];
    self.search.placeholderString = @"Search open tabs";
    self.search.delegate = self;
    [container addSubview:self.search];
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0,0,420,236)];
    scroll.hasVerticalScroller = YES;
    self.table = [[NSTableView alloc] initWithFrame:scroll.bounds];
    self.table.headerView = nil;
    self.table.rowHeight = 26;
    self.table.dataSource = self;
    self.table.delegate = self;
    self.table.target = self;
    self.table.doubleAction = @selector(choose:);
    NSTableColumn *col = [[NSTableColumn alloc] initWithIdentifier:@"name"];
    col.width = 398;
    [self.table addTableColumn:col];
    scroll.documentView = self.table;
    [container addSubview:scroll];
    self.alert.accessoryView = container;
    self.alert.window.initialFirstResponder = self.search;
    self.matches = [NSMutableArray new];
    [self filter];
    if (test) {
        self.search.stringValue = @"한글";
        [self filter];
    } else if (self.alert.runModal != NSAlertFirstButtonReturn) return -1;
    NSInteger row = self.table.selectedRow;
    return row < 0 ? -1 : self.matches[row].integerValue;
}
@end

NSInteger fp_find(const char *const *titles, NSUInteger count, int test) {
    FPTabPicker *picker = [FPTabPicker new];
    picker.names = [NSMutableArray new];
    for (NSUInteger i = 0; i < count; ++i)
        [picker.names addObject:[NSString stringWithUTF8String:titles[i]]];
    return [picker run:test != 0];
}

void fp_status(const char *text) {
    static NSStatusItem *item;
    if (!text) {
        if (item) [NSStatusBar.systemStatusBar removeStatusItem:item];
        item = nil;
        return;
    }
    if (!item) {
        item = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
        item.button.toolTip = @"figma-plus · Web content RAM";
    }
    item.button.title = [NSString stringWithFormat:@"F+  %s", text];
}

typedef void (*FPAction)(const char *);
@interface FPMenuTarget : NSObject
@property(nonatomic,assign) FPAction action;
@end
@implementation FPMenuTarget
- (void)toggleSleep:(NSMenuItem *)item {
    self.action([item.representedObject UTF8String]);
}
@end

void fp_decorate(void *raw, const char *label, const char *symbol, FPAction callback) {
    NSWindow *window = (__bridge NSWindow *)raw;
    NSView *view = window.tab.accessoryView;
    if (!view) return;
    static FPMenuTarget *target;
    if (!target) {
        target = [FPMenuTarget new];
        target.action = callback;
    }
    if (!view.menu) {
        NSMenu *menu = [NSMenu new];
        NSMenuItem *item = [menu addItemWithTitle:@"Sleep or Wake Tab…" action:@selector(toggleSleep:) keyEquivalent:@""];
        item.target = target;
        item.representedObject = [NSString stringWithUTF8String:label];
        view.menu = menu;
    }
    NSString *prefix = [NSString stringWithUTF8String:symbol];
    NSString *title = prefix.length ? [NSString stringWithFormat:@"%@  %@",prefix,window.title] : window.title;
    if (![window.tab.title isEqualToString:title]) window.tab.title = title;
}

int fp_background(void *raw, int switchAway) {
    NSWindow *window = (__bridge NSWindow *)raw;
    NSWindowTabGroup *group = window.tabGroup;
    if (group.windows.count < 2) return 0;
    if (group.selectedWindow == window && switchAway) {
        NSUInteger index = [group.windows indexOfObjectIdenticalTo:window];
        if (index == NSNotFound) return 0;
        group.selectedWindow = group.windows[(index+1) % group.windows.count];
    }
    return group.selectedWindow != nil && group.selectedWindow != window;
}
