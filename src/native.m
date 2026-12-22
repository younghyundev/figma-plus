#import <AppKit/AppKit.h>
#import <mach/mach_time.h>

double fp_ns_per_tick(void) {
    mach_timebase_info_data_t scale;
    if (mach_timebase_info(&scale) != KERN_SUCCESS || !scale.denom) return 0;
    return (double)scale.numer / scale.denom;
}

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

// Synchronous snapshot owned by Rust for the lifetime of the alert.
typedef struct {
    const char *title;
    uint64_t minutes;
    int64_t mib;
    uint8_t shared, selected;
} FPReviewRow;

@interface FPReview : NSObject
@property(nonatomic,strong) NSMutableArray<NSButton *> *checks;
@property(nonatomic,strong) NSTextField *summary;
@property(nonatomic,strong) NSButton *synced, *submit;
@property(nonatomic,assign) FPReviewRow *rows;
@property(nonatomic) BOOL korean;
@end

@implementation FPReview
- (void)update:(id)sender {
    unsigned long long total = 0;
    NSUInteger count = 0, measured = 0;
    for (NSUInteger i=0; i<self.checks.count; ++i) {
        if (self.checks[i].state != NSControlStateValueOn) continue;
        count++;
        if (!self.rows[i].shared && self.rows[i].mib >= 0) {
            total += self.rows[i].mib;
            measured++;
        }
    }
    if (sender != self.synced) self.synced.state = NSControlStateValueOff;
    NSString *amount = measured ? [NSString stringWithFormat:@"%llu MiB",total] : @"—";
    self.summary.stringValue = [NSString stringWithFormat:
        self.korean ? @"%lu개 선택  ·  예상 절감량 %@" : @"%lu selected  ·  Estimated savings %@",
        (unsigned long)count,amount];
    self.submit.enabled = count && self.synced.state == NSControlStateValueOn;
}
@end

int fp_review(FPReviewRow *rows, NSUInteger count, int test) {
    FPReview *ui = [FPReview new];
    BOOL ko = [NSLocale.preferredLanguages.firstObject hasPrefix:@"ko"];
    ui.korean = ko;
    ui.rows = rows;
    NSAlert *alert = [NSAlert new];
    alert.messageText = ko ? @"비활성 문서 탭 검토" : @"Review Inactive Tabs";
    if (!count) {
        alert.informativeText = ko ? @"30분 이상 비활성 상태인 문서 탭이 없습니다. 고정하거나 절전을 예약한 탭은 제외됩니다." :
            @"No document tabs have been inactive for 30 minutes. Pinned and scheduled tabs are excluded.";
        [alert addButtonWithTitle:ko ? @"확인" : @"OK"];
        if (!test) [alert runModal];
        return 0;
    }
    alert.informativeText = ko ?
        @"30분 이상 열어 보지 않은 문서입니다. 절전 시 동기화되지 않은 수정 사항과 실행 취소 기록, 확대 상태가 사라질 수 있습니다." :
        @"These documents have been inactive for at least 30 minutes. Deep sleep can discard unsynced edits, undo history and zoom.";
    ui.submit = [alert addButtonWithTitle:ko ? @"선택한 탭 절전" : @"Sleep Selected Tabs"];
    [alert addButtonWithTitle:ko ? @"취소" : @"Cancel"].keyEquivalent = @"\033";
    CGFloat height = MIN(8,count)*30;
    NSView *panel = [[NSView alloc] initWithFrame:NSMakeRect(0,0,454,height+90)];
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0,90,454,height)];
    scroll.hasVerticalScroller = YES;
    scroll.autohidesScrollers = YES;
    NSView *list = [[NSView alloc] initWithFrame:NSMakeRect(0,0,432,count*30)];
    ui.checks = [NSMutableArray new];
    for (NSUInteger i=0; i<count; ++i) {
        NSString *name = [NSString stringWithUTF8String:rows[i].title];
        NSString *ram = rows[i].mib < 0 ? @"—" : [NSString stringWithFormat:@"%lld MiB",rows[i].mib];
        if (rows[i].shared) ram = [ram stringByAppendingString:ko ? @" (공유)" : @" (shared)"];
        NSString *detail = [NSString stringWithFormat:ko ? @"%llu분  ·  %@" : @"%llu min  ·  %@",rows[i].minutes,ram];
        CGFloat y = (count-i-1)*30;
        NSButton *check = [NSButton checkboxWithTitle:name target:ui action:@selector(update:)];
        check.frame = NSMakeRect(2,y+3,252,24);
        check.cell.lineBreakMode = NSLineBreakByTruncatingMiddle;
        check.toolTip = name;
        check.accessibilityHelp = detail;
        check.state = NSControlStateValueOn;
        [ui.checks addObject:check];
        [list addSubview:check];
        NSTextField *label = [NSTextField labelWithString:detail];
        label.frame = NSMakeRect(255,y+5,176,20);
        label.font = [NSFont monospacedDigitSystemFontOfSize:12 weight:NSFontWeightRegular];
        label.textColor = NSColor.secondaryLabelColor;
        label.alignment = NSTextAlignmentRight;
        [list addSubview:label];
    }
    scroll.documentView = list;
    [list scrollPoint:NSMakePoint(0,count*30-height)];
    [panel addSubview:scroll];
    ui.summary = [NSTextField labelWithString:@""];
    ui.summary.frame = NSMakeRect(0,58,454,22);
    ui.summary.font = [NSFont boldSystemFontOfSize:13];
    [panel addSubview:ui.summary];
    NSTextField *note = [NSTextField labelWithString:ko ?
        @"공유 프로세스와 측정할 수 없는 탭은 예상 절감량에서 제외합니다." :
        @"Estimates exclude shared processes and unavailable readings."];
    note.textColor = NSColor.secondaryLabelColor;
    note.font = [NSFont systemFontOfSize:12];
    note.frame = NSMakeRect(0,36,454,20);
    [panel addSubview:note];
    ui.synced = [NSButton checkboxWithTitle:ko ? @"선택한 문서가 모두 동기화된 것을 확인했습니다." :
        @"I verified that all selected documents have synced." target:ui action:@selector(update:)];
    ui.synced.frame = NSMakeRect(0,2,454,24);
    [panel addSubview:ui.synced];
    alert.accessoryView = panel;
    [ui update:nil];
    if (test) {
        if (ui.submit.enabled) return -1;
        [ui.synced performClick:nil];
        if (!ui.submit.enabled) return -1;
        [ui.checks.firstObject performClick:nil];
        if (ui.submit.enabled || ui.synced.state != NSControlStateValueOff) return -1;
        if (test == 1) return 0;
        if (test != 3) [ui.checks.firstObject performClick:nil];
        [ui.synced performClick:nil];
    } else if ([alert runModal] != NSAlertFirstButtonReturn) return 0;
    if (!ui.submit.enabled) return -1;
    for (NSUInteger i=0; i<count; ++i) rows[i].selected = ui.checks[i].state == NSControlStateValueOn;
    return 1;
}

// Episodes are counted per event, so one that starts and ends between two
// periodic readings is still seen. Warning to critical is one episode.
typedef struct { int pressured; unsigned long episodes; } FPPressure;
static void recordPressure(FPPressure *state, unsigned long data) {
    int now = (data & (DISPATCH_MEMORYPRESSURE_WARN | DISPATCH_MEMORYPRESSURE_CRITICAL)) != 0;
    if (now && !state->pressured) state->episodes++;
    state->pressured = now;
}

static FPPressure pressureState;
static BOOL pressureUnknown;

// The handler and Rust's periodic checks all run on the main queue.
static void watchPressure(void) {
    static dispatch_source_t monitor;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        monitor = dispatch_source_create(DISPATCH_SOURCE_TYPE_MEMORYPRESSURE, 0,
            DISPATCH_MEMORYPRESSURE_NORMAL | DISPATCH_MEMORYPRESSURE_WARN |
            DISPATCH_MEMORYPRESSURE_CRITICAL, dispatch_get_main_queue());
        if (!monitor) { pressureUnknown = YES; return; }
        dispatch_source_set_event_handler(monitor, ^{
            recordPressure(&pressureState, dispatch_source_get_data(monitor));
        });
        dispatch_resume(monitor);
    });
}

// Preload stays conservative when the monitor could not be created.
int fp_memory_pressure(void) {
    watchPressure();
    return pressureUnknown ? 1 : pressureState.pressured;
}

// For the low memory notice: -1 when the monitor could not be created, so an
// unknown state never notifies. Otherwise the current state, with the number
// of episodes started since launch.
int fp_pressure_episodes(unsigned long *episodes) {
    watchPressure();
    if (pressureUnknown) return -1;
    *episodes = pressureState.episodes;
    return pressureState.pressured;
}

int fp_test_pressure_episodes(void) {
    FPPressure state = {0, 0};
    unsigned long normal = DISPATCH_MEMORYPRESSURE_NORMAL, warn = DISPATCH_MEMORYPRESSURE_WARN,
        critical = DISPATCH_MEMORYPRESSURE_CRITICAL;
    recordPressure(&state, normal);
    if (state.pressured || state.episodes) return 1;
    recordPressure(&state, warn);
    recordPressure(&state, critical);
    recordPressure(&state, warn);
    if (!state.pressured || state.episodes != 1) return 2;
    // Released and back before the next reading: a second episode.
    recordPressure(&state, normal);
    recordPressure(&state, critical);
    if (!state.pressured || state.episodes != 2) return 3;
    // Started and ended between readings: counted, though no longer pressured.
    recordPressure(&state, normal);
    recordPressure(&state, warn);
    recordPressure(&state, normal);
    return !state.pressured && state.episodes == 3 ? 0 : 4;
}
