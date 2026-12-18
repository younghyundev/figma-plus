#import <Cocoa/Cocoa.h>

bool fp_history_korean(void) {
    return [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"];
}

static NSString *local(NSString *en, NSString *ko) {
    return fp_history_korean() ? ko : en;
}

@interface FPHistoryGraph : NSTableCellView
@property(nonatomic, strong) NSDictionary *row;
@end

@implementation FPHistoryGraph
- (void)setBackgroundStyle:(NSBackgroundStyle)style {
    [super setBackgroundStyle:style];
    self.needsDisplay = YES;
}

- (void)drawRect:(NSRect)dirty {
    NSRect area = NSInsetRect(self.bounds, 3, 4);
    CGFloat step = area.size.width / [_row[@"points"] count];
    CGFloat scale = area.size.height / MAX(1, [_row[@"peak"] doubleValue]);
    NSColor *color = self.backgroundStyle == NSBackgroundStyleEmphasized
        ? NSColor.alternateSelectedControlTextColor : NSColor.systemBlueColor;
    [color setFill];
    // Keep isolated readings visible even at sub-point widths.
    CGFloat pixel = 1 / MAX(1, self.window.backingScaleFactor);

    NSUInteger i = 0;
    for (id point in _row[@"points"]) {
        CGFloat x = area.origin.x + i++ * step;
        if (point == NSNull.null) continue;
        CGFloat height = MAX(1, [point doubleValue] * scale);
        NSRectFill(NSMakeRect(x, area.origin.y, MAX(step, pixel), height));
    }
}
@end

static NSSortDescriptor *descriptor(NSString *key) {
    if ([key isEqual:@"title"])
        return [NSSortDescriptor sortDescriptorWithKey:key ascending:YES
                                             selector:@selector(localizedStandardCompare:)];
    return [NSSortDescriptor sortDescriptorWithKey:key ascending:NO];
}

static NSUInteger selectedIndex(NSArray *rows, NSString *key) {
    if (!key) return NSNotFound;
    for (NSUInteger i = 0; i < rows.count; i++) {
        if ([rows[i][@"key"] isEqual:key]) return i;
    }
    return NSNotFound;
}

bool fp_history_sort_test(void) {
    @autoreleasepool {
        NSArray *rows = @[@{@"current":@(-1), @"title":@"A"},
                          @{@"current":@9, @"title":@"C"},
                          @{@"current":@100, @"title":@"B", @"key":@"docB"}];
        NSArray *sorted = [rows sortedArrayUsingDescriptors:@[descriptor(@"current")]];
        NSArray *names = [rows sortedArrayUsingDescriptors:@[descriptor(@"title")]];
        return sorted[0] == rows[2] && sorted[2] == rows[0] && names[1] == rows[2] &&
            selectedIndex(sorted, @"docB") == 0 && selectedIndex(names, @"docB") == 1 &&
            selectedIndex(names, @"removed") == NSNotFound;
    }
}

@interface FPHistory : NSWindowController <NSTableViewDataSource, NSTableViewDelegate, NSWindowDelegate>
@property(nonatomic, strong) NSTableView *table;
@property(nonatomic, strong) NSTextField *empty;
@property(nonatomic, strong) NSArray *rows;
@end

static FPHistory *history;
extern void fp_history_became_visible(void);
bool fp_history_open(void);

@implementation FPHistory
- (instancetype)init {
    NSRect frame = NSMakeRect(0, 0, 976, 420);
    NSWindow *window = [[NSWindow alloc] initWithContentRect:frame
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                  NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
        backing:NSBackingStoreBuffered defer:NO];
    if (!(self = [super initWithWindow:window])) return nil;
    window.releasedWhenClosed = NO;
    window.restorable = NO;
    window.tabbingMode = NSWindowTabbingModeDisallowed;
    window.delegate = self;
    window.title = local(@"Tab Memory History", @"탭 메모리 기록");
    window.contentMinSize = NSMakeSize(680, 240);
    [window center];

    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:frame];
    scroll.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    scroll.hasVerticalScroller = YES;
    scroll.hasHorizontalScroller = YES;
    scroll.autohidesScrollers = YES;
    _table = [[NSTableView alloc] initWithFrame:frame];
    _table.rowHeight = 34;
    _table.usesAlternatingRowBackgroundColors = YES;
    _table.columnAutoresizingStyle = NSTableViewLastColumnOnlyAutoresizingStyle;
    NSArray *keys = @[@"title", @"current", @"peak", @"average", @"points"];
    NSArray *titles = @[local(@"Document", @"문서"), local(@"Now", @"지금"),
        local(@"Peak (24 h)", @"최고(24시간)"), local(@"Average (24 h)", @"평균(24시간)"),
        local(@"10-minute peaks (24 h)", @"10분별 최고(24시간)")];
    CGFloat widths[] = {220, 148, 148, 148, 260};
    for (NSUInteger i = 0; i < keys.count; i++) {
        NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:keys[i]];
        column.title = titles[i];
        column.minWidth = 100;
        column.width = widths[i];
        if (i < 4) column.sortDescriptorPrototype = descriptor(keys[i]);
        [_table addTableColumn:column];
    }
    _table.sortDescriptors = @[descriptor(@"current")];
    _table.delegate = self;
    _table.dataSource = self;
    scroll.documentView = _table;
    [window.contentView addSubview:scroll];
    _empty = [NSTextField labelWithString:local(@"No history yet", @"아직 기록이 없습니다")];
    _empty.textColor = NSColor.secondaryLabelColor;
    _empty.translatesAutoresizingMaskIntoConstraints = NO;
    [window.contentView addSubview:_empty];
    [_empty.centerXAnchor constraintEqualToAnchor:window.contentView.centerXAnchor].active = YES;
    [_empty.centerYAnchor constraintEqualToAnchor:window.contentView.centerYAnchor].active = YES;
    return self;
}

- (void)windowDidChangeOcclusionState:(NSNotification *)notification {
    if (history == self && fp_history_open()) fp_history_became_visible();
}

- (void)windowWillClose:(NSNotification *)notification {
    history = nil;
}

- (NSInteger)numberOfRowsInTableView:(NSTableView *)table {
    return _rows.count;
}

- (void)tableView:(NSTableView *)table sortDescriptorsDidChange:(NSArray *)previous {
    [self reloadRows:_rows];
}

- (void)reloadRows:(NSArray *)rows {
    NSInteger index = _table.selectedRow;
    NSString *key = index >= 0 ? _rows[index][@"key"] : nil;
    _rows = [rows sortedArrayUsingDescriptors:_table.sortDescriptors];
    _empty.hidden = rows.count > 0;
    [_table reloadData];
    NSUInteger next = selectedIndex(_rows, key);
    if (next == NSNotFound) [_table deselectAll:nil];
    else [_table selectRowIndexes:[NSIndexSet indexSetWithIndex:next] byExtendingSelection:NO];
}

- (NSView *)tableView:(NSTableView *)table viewForTableColumn:(NSTableColumn *)column row:(NSInteger)i {
    NSDictionary *row = _rows[i];
    NSString *key = column.identifier;
    if ([key isEqual:@"points"]) {
        FPHistoryGraph *graph = [table makeViewWithIdentifier:key owner:self];
        if (!graph) graph = [[FPHistoryGraph alloc] initWithFrame:NSZeroRect];
        graph.identifier = key;
        graph.row = row;
        graph.needsDisplay = YES;
        return graph;
    }
    NSTableCellView *cell = [table makeViewWithIdentifier:key owner:self];
    if (!cell) {
        cell = [[NSTableCellView alloc] initWithFrame:NSZeroRect];
        cell.identifier = key;
        NSTextField *label = [NSTextField labelWithString:@""];
        label.translatesAutoresizingMaskIntoConstraints = NO;
        label.lineBreakMode = NSLineBreakByTruncatingTail;
        if (![key isEqual:@"title"]) label.alignment = NSTextAlignmentRight;
        [cell addSubview:label];
        cell.textField = label;
        [NSLayoutConstraint activateConstraints:@[
            [label.leadingAnchor constraintEqualToAnchor:cell.leadingAnchor],
            [label.trailingAnchor constraintEqualToAnchor:cell.trailingAnchor],
            [label.centerYAnchor constraintEqualToAnchor:cell.centerYAnchor]
        ]];
    }
    NSTextField *field = cell.textField;
    if ([key isEqual:@"title"]) {
        field.stringValue = row[key];
    } else {
        long long bytes = [row[key] longLongValue];
        BOOL shared = [row[[key stringByAppendingString:@"Shared"]] boolValue];
        field.stringValue = bytes < 0 ? @"—" : [NSString stringWithFormat:@"%lld MiB%@",
            bytes >> 20, shared ? local(@" (shared)", @" (공유)") : @""];
    }
    cell.toolTip = field.stringValue;
    return cell;
}
@end

bool fp_history_open(void) {
    NSWindow *window = history.window;
    return window && !window.miniaturized && (window.occlusionState & NSWindowOcclusionStateVisible);
}

void fp_history_render(const uint8_t *data, size_t len, bool show) {
    if (show && !history) history = [[FPHistory alloc] init];
    NSData *json = [NSData dataWithBytes:data length:len];
    NSArray *rows = [NSJSONSerialization JSONObjectWithData:json options:0 error:NULL];
    [history reloadRows:rows];
    if (show) {
        if (history.window.miniaturized) [history.window deminiaturize:nil];
        [history.window makeKeyAndOrderFront:nil];
    }
}

bool fp_history_smoke(void) {
    BOOL ok = history.window.visible && history.table.numberOfRows > 0 &&
              history.table.numberOfColumns == 5 && history.empty.hidden;
    [history.window close];
    return ok && !fp_history_open();
}
