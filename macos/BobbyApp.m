#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>

@interface BobbyAppDelegate : NSObject <NSApplicationDelegate, WKUIDelegate>
@property (strong) NSWindow *window;
@property (strong) WKWebView *webView;
@property (strong) NSTask *serverTask;
@end

@implementation BobbyAppDelegate

- (void)setupMenuBar {
    NSMenu *mainMenu = [[NSMenu alloc] init];

    NSMenuItem *appItem = [[NSMenuItem alloc] init];
    [mainMenu addItem:appItem];
    NSMenu *appMenu = [[NSMenu alloc] initWithTitle:@"JackJester"];
    [appMenu addItemWithTitle:@"Quit JackJester" action:@selector(terminate:) keyEquivalent:@"q"];
    appItem.submenu = appMenu;

    NSMenuItem *editItem = [[NSMenuItem alloc] init];
    [mainMenu addItem:editItem];
    NSMenu *editMenu = [[NSMenu alloc] initWithTitle:@"Edit"];
    [editMenu addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@"z"];
    [editMenu addItemWithTitle:@"Redo" action:@selector(redo:) keyEquivalent:@"Z"];
    [editMenu addItem:[NSMenuItem separatorItem]];
    [editMenu addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [editMenu addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [editMenu addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [editMenu addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    editItem.submenu = editMenu;

    NSApp.mainMenu = mainMenu;
}

- (void)startBackendOnPort:(NSInteger)port {
    NSString *bundlePath = [[NSBundle mainBundle] bundlePath];
    NSString *enginePath = [bundlePath stringByAppendingPathComponent:@"Contents/MacOS/bobby"];
    NSString *parentDir = [bundlePath stringByDeletingLastPathComponent];
    NSString *defaultScene = [parentDir stringByAppendingPathComponent:@"examples/cybernetic_sculpture.bobby"];

    NSTask *task = [[NSTask alloc] init];
    task.executableURL = [NSURL fileURLWithPath:enginePath];
    task.currentDirectoryURL = [NSURL fileURLWithPath:parentDir];
    if ([[NSFileManager defaultManager] fileExistsAtPath:defaultScene]) {
        task.arguments = @[@"preview", defaultScene, @"--port", [NSString stringWithFormat:@"%ld", (long)port]];
    } else {
        task.arguments = @[@"serve", @"--port", [NSString stringWithFormat:@"%ld", (long)port]];
    }
    NSError *err = nil;
    [task launchAndReturnError:&err];
    self.serverTask = task;
}

- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    [self setupMenuBar];
    NSInteger port = 18080;
    [self startBackendOnPort:port];

    NSRect frame = NSMakeRect(0, 0, 1440, 900);
    self.window = [[NSWindow alloc]
        initWithContentRect:frame
                  styleMask:(NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                             NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable)
                    backing:NSBackingStoreBuffered
                      defer:NO];
    self.window.title = @"JackJester — AI-Driven 3D & CAD Environment";
    self.window.backgroundColor = [NSColor colorWithCalibratedRed:0.12 green:0.12 blue:0.13 alpha:1.0];
    [self.window center];

    WKWebViewConfiguration *cfg = [[WKWebViewConfiguration alloc] init];
    self.webView = [[WKWebView alloc] initWithFrame:frame configuration:cfg];
    self.webView.UIDelegate = self;
    [self.webView setValue:@NO forKey:@"drawsBackground"];
    self.window.contentView = self.webView;
    [self.window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];

    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.35 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        NSURL *url = [NSURL URLWithString:[NSString stringWithFormat:@"http://127.0.0.1:%ld/", (long)port]];
        [self.webView loadRequest:[NSURLRequest requestWithURL:url]];
    });
}

- (void)webView:(WKWebView *)webView
    runOpenPanelWithParameters:(WKOpenPanelParameters *)parameters
              initiatedByFrame:(WKFrameInfo *)frame
             completionHandler:(void (^)(NSArray<NSURL *> * _Nullable))completionHandler {
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.canChooseFiles = YES;
    panel.canChooseDirectories = NO;
    panel.allowsMultipleSelection = parameters.allowsMultipleSelection;
    [panel beginSheetModalForWindow:self.window completionHandler:^(NSModalResponse resp) {
        completionHandler(resp == NSModalResponseOK ? panel.URLs : nil);
    }];
}

- (void)applicationWillTerminate:(NSNotification *)notification {
    [self.serverTask terminate];
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    return YES;
}

@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        BobbyAppDelegate *delegate = [[BobbyAppDelegate alloc] init];
        app.delegate = delegate;
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        [app run];
    }
    return 0;
}
