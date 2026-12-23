#import "../src/titled_link.m"
#import "test_exit.h"

int main(void) {
    @autoreleasepool {
        fp_test_exit_quietly();
        for (NSString *suffix in @[@" – Figma",@" - Figma",@" | Figma"]) {
            NSString *file = [@"  ★ 파일\n 이름" stringByAppendingString:suffix];
            assert([linkTitle(file,nil) isEqual:@"파일 이름"]);
            assert([linkTitle(file,@"  레이어\n A ") isEqual:@"파일 이름 – 레이어 A"]);
        }
        NSString *longName = [@"" stringByPaddingToLength:402 withString:@"😀" startingAtIndex:0];
        assert(linkTitle(longName,nil).length == 400);
        assert([markdown(@"[a]\\", @"a (b)") isEqual:@"[\\[a\\]\\\\](a%20%28b%29)"]);
        assert([markdown(@"A", @"https://figma.com/design/A?q=\\_1") isEqual:
            @"[A](https://figma.com/design/A?q=%5C_1)"]);
        NSPasteboard *board = [NSPasteboard pasteboardWithUniqueName];
        NSString *url = @"https://figma.com/design/A?a=1&b=2";
        NSString *title = @"한글 <&\"'>";
        assert(writeTitle(board,title,url));
        assert([[board stringForType:NSPasteboardTypeHTML] isEqual:
            @"<a href=\"https://figma.com/design/A?a=1&amp;b=2\">한글 &lt;&amp;&quot;&#39;&gt;</a>"]);
        assert([[board stringForType:NSPasteboardTypeString] isEqual:markdown(title,url)]);
        NSData *data = [board dataForType:NSPasteboardTypeRTF];
        assert(data.length);
        NSAttributedString *link = [[NSAttributedString alloc] initWithRTF:data documentAttributes:nil];
        assert([link.string isEqual:title]);
        assert([[[link attribute:NSLinkAttributeName atIndex:0 effectiveRange:NULL] description] isEqual:url]);
        [board releaseGlobally];
    }
}
