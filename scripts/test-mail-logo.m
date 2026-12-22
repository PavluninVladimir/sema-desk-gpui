// Проверка в нативном WebKit, без сети и профиля Сёмы.
// clang -fobjc-arc -framework Cocoa -framework QuartzCore -framework WebKit scripts/test-mail-logo.m -o /tmp/test-mail-logo && /tmp/test-mail-logo
#import "../src/letter_html.m"

static void tick(void) {
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.005]];
}

static BOOL checkLogo(void *handle, NSWindow *window, int width, NSString *picture, BOOL loaded) {
    DeskLetterView *web = (__bridge DeskLetterView *)handle;
    NSString *letter = [NSString stringWithFormat:
        @"<table style='width:100%%;'><tr><td style='width:100%%;'>Уведомление из Jira</td>"
         "<td style='width:16px;'><a>%@</a></td></tr></table>", picture];
    NSData *data = [letter dataUsingEncoding:NSUTF8StringEncoding];
    CFAbsoluteTime limit = CFAbsoluteTimeGetCurrent() + 10;
    desk_letter_load(handle, data.bytes, data.length);
    desk_letter_frame(handle, (__bridge void *)window.contentView, 0, 0, width, 500, 0, 0, width, 500, NULL);
    while (!desk_letter_state(handle) && CFAbsoluteTimeGetCurrent() < limit) tick();
    if (desk_letter_state(handle) != 1) return NO;
    __block BOOL done = NO, success = NO;
    [web callAsyncJavaScript:
        @"const row=document.querySelector('tr').getBoundingClientRect();"
         "const box=document.querySelector('img, [data-desk-alt]').getBoundingClientRect();"
         "return document.documentElement.scrollWidth <= width && row.height < 64 && box.height > 0 && "
         "(!loaded || (box.width === 16 && box.height === 16));"
        arguments:@{@"width": @(width), @"loaded": @(loaded)}
        inFrame:nil inContentWorld:WKContentWorld.defaultClientWorld
        completionHandler:^(id result, NSError *error) {
            success = !error && [result boolValue];
            done = YES;
        }];
    while (!done && CFAbsoluteTimeGetCurrent() < limit) tick();
    return done && success;
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,960,550)
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        void *handle = desk_letter_new();
        NSString *longLabel = [@"Atlassian logo " stringByPaddingToLength:400 withString:@"logo " startingAtIndex:0];
        NSArray *samples = @[
            @"<span data-desk-alt=''>Atlassian logo</span>",
            [NSString stringWithFormat:@"<span data-desk-alt=''>%@</span>", longLabel],
            @"<img src='data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==' style='width:16px;'>"
        ];
        for (NSNumber *width in @[@380, @535, @920]) {
            for (NSUInteger i = 0; i < samples.count; i++) {
                if (!checkLogo(handle, window, width.intValue, samples[i], i == 2)) {
                    NSLog(@"Ошибка вёрстки при ширине %@, образец %lu", width, (unsigned long)i);
                    desk_letter_release(handle);
                    return 1;
                }
            }
        }
        desk_letter_release(handle);
        puts("WebKit: 9/9");
        return 0;
    }
}
