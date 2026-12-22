// Included by strip.m after the private FPCell declaration.
static NSString *fileTitle(NSString *title) {
    for (NSString *suffix in @[@" – Figma",@" - Figma",@" | Figma"]) {
        if ([title hasSuffix:suffix]) title=[title substringToIndex:title.length-suffix.length];
    }
    return title;
}

static NSString *withoutPin(NSString *title) {
    return [title hasPrefix:@"★ "] ? [title substringFromIndex:@"★ ".length] : title;
}

// Shared with the Rust model when comparing an alias to the file name.
NSString *fp_alias_file_name(NSString *title) NS_RETURNS_RETAINED {
    NSString *name=[fileTitle(withoutPin(title))
        stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    return name.length ? name : title;
}

static NSString *aliasEditorValue(NSString *title,NSString *alias) {
    if (!alias) return fp_alias_file_name(title);
    return [title hasPrefix:@"★ "] ? withoutPin(alias) : alias;
}

static void updateCaption(FPCell *c,NSString *title,NSString *alias,NSString *symbol,NSString *ram,NSInteger warning) {
    if (![(ram ?: c.ram) hasSuffix:@" MiB"]) warning=0;
    if (warning==c.warning && [title isEqual:c.name] && (alias==c.alias || [alias isEqual:c.alias]) &&
        [symbol isEqual:c.symbol] && (!ram || [ram isEqual:c.ram])) return;
    c.warning=warning;
    c.name=title; c.alias=alias; c.symbol=symbol;
    if (ram) c.ram=ram;
    NSString *usage=[c.ram isEqual:@"◌"] ? localized(@"Deep sleep · Select to reload",@"깊은 절전 · 선택하면 다시 열립니다") : c.ram;
    c.captionHint=[NSString stringWithFormat:@"%@  ·  %@",c.name,usage];
    if (warning) c.captionHint=[c.captionHint stringByAppendingFormat:
        localized(@"\nRAM Warning: %ld GiB reached",@"\nRAM 경고: %ld GiB 넘음"),(long)warning];
    if (!previewSuppressesTip(c.hovering,c.selectedTab)) c.toolTip=c.captionHint;
    c.accessibilityLabel=alias ? [NSString stringWithFormat:@"%@  ·  %@",alias,c.captionHint] : c.captionHint;
    c.needsDisplay=YES;
    refreshPreview(c.key);
}

@implementation FPStrip (AliasEditor)
- (void)editAlias:(NSMenuItem *)item {
    FPCell *tab=[self lookup:[item.representedObject substringFromIndex:@"set-alias/".length]];
    if (!tab || !self.window) return;
    NSString *key=tab.key;
    NSAlert *sheet=[NSAlert new];
    sheet.messageText=localized(@"Set Alias",@"별칭 지정");
    [sheet addButtonWithTitle:localized(@"Apply",@"적용")].keyEquivalent=@"\r";
    [sheet addButtonWithTitle:localized(@"Cancel",@"취소")].keyEquivalent=@"\e";
    NSTextField *field=[[NSTextField alloc] initWithFrame:NSMakeRect(0,0,240,24)];
    field.usesSingleLineMode=YES;
    field.font=[NSFont menuFontOfSize:0];
    field.accessibilityLabel=sheet.messageText;
    field.stringValue=aliasEditorValue(tab.name,tab.alias);
    sheet.accessoryView=field;
    sheet.window.initialFirstResponder=field;
    [sheet beginSheetModalForWindow:self.window completionHandler:^(NSModalResponse response) {
        if (response==NSAlertFirstButtonReturn && self.invoke && [self lookup:key]==tab)
            self.invoke([NSString stringWithFormat:@"alias/%@/%@",key,field.stringValue]);
    }];
    [field selectText:nil];
}
@end

static void addAliases(FPStrip *strip, NSMenu *menu, FPCell *tab) {
    [strip add:menu text:localized(@"Set Alias…",@"별칭 지정…")
        command:[@"set-alias/" stringByAppendingString:tab.key]];
    menu.itemArray.lastObject.action=@selector(editAlias:);
    if (tab.alias) [strip add:menu text:localized(@"Clear Alias",@"별칭 지우기")
        command:[NSString stringWithFormat:@"alias/%@/",tab.key]];
}
