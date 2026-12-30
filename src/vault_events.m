#import <AppKit/AppKit.h>

// Installed once at startup. No credentials or application state cross
// this callback. Wake is a second chance if the machine slept immediately.
void sema_watch_vault_events(void (*lock)(void)) {
    NSNotificationCenter *center = NSWorkspace.sharedWorkspace.notificationCenter;
    for (NSNotificationName name in @[NSWorkspaceWillSleepNotification,
                                      NSWorkspaceDidWakeNotification,
                                      NSWorkspaceSessionDidResignActiveNotification,
                                      NSWorkspaceWillPowerOffNotification]) {
        [center addObserverForName:name object:nil queue:nil
                        usingBlock:^(__unused NSNotification *note) { lock(); }];
    }
    [NSDistributedNotificationCenter.defaultCenter
        addObserverForName:@"com.apple.screenIsLocked" object:nil queue:nil
        usingBlock:^(__unused NSNotification *note) { lock(); }];
}
