#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>

// Вызывается с фонового потока. Подтверждение остаётся системным.
int desk_alert_permission(void) {
    @autoreleasepool {
        if (![NSBundle mainBundle].bundleIdentifier.length) return -2;
        UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block int outcome = -1;
        [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound
                             completionHandler:^(BOOL granted, NSError *error) {
            outcome = error ? -1 : (granted ? 1 : 0);
            dispatch_semaphore_signal(done);
        }];
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 120 * NSEC_PER_SEC))) return -1;
        return outcome;
    }
}

void desk_alert_post(void) {
    @autoreleasepool {
        if (![NSBundle mainBundle].bundleIdentifier.length) return;
        UNMutableNotificationContent *content = [UNMutableNotificationContent new];
        content.title = @"Сёма";
        content.body = @"В уведомлениях появился новый запрос.";
        content.sound = UNNotificationSound.defaultSound;
        UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:@"desk.pending" content:content trigger:nil];
        [UNUserNotificationCenter.currentNotificationCenter addNotificationRequest:request withCompletionHandler:nil];
    }
}
