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

// Идентификаторы принадлежат конкретному пространству. Текста задачи в
// системной очереди нет. Запросы других пространств остаются нетронутыми.
@interface SemaTaskPresenter : NSObject <UNUserNotificationCenterDelegate>
@end
@implementation SemaTaskPresenter
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))completion {
    completion(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionSound);
}
@end

void desk_task_signals(uint64_t profile, const int64_t *triples, size_t count) {
    @autoreleasepool {
        if (![NSBundle mainBundle].bundleIdentifier.length) return;
        static SemaTaskPresenter *presenter;
        static dispatch_once_t once;
        dispatch_once(&once, ^{
            presenter = [SemaTaskPresenter new];
            UNUserNotificationCenter.currentNotificationCenter.delegate = presenter;
        });
        UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
        NSString *prefix = [NSString stringWithFormat:@"sema.task.%llu.",profile];
        NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
        NSArray *old = [defaults arrayForKey:prefix] ?: @[];
        NSMutableArray *keys = [NSMutableArray array];
        NSMutableArray *requests = [NSMutableArray array];
        NSCalendar *calendar = [[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian];
        calendar.timeZone = [NSTimeZone timeZoneForSecondsFromGMT:0];
        for (size_t i=0; i<count; i++) {
            int64_t task = triples[3*i], at = triples[3*i+1];
            BOOL alarm = triples[3*i+2] != 0;
            NSDate *date = [NSDate dateWithTimeIntervalSince1970:at];
            if (date.timeIntervalSinceNow <= 0) continue;
            NSString *key = [prefix stringByAppendingFormat:@"%lld.%lld",task,at];
            [keys addObject:key];
            NSDateComponents *when = [calendar components:(NSCalendarUnitYear|NSCalendarUnitMonth|NSCalendarUnitDay|NSCalendarUnitHour|NSCalendarUnitMinute|NSCalendarUnitSecond) fromDate:date];
            when.timeZone = calendar.timeZone;
            UNMutableNotificationContent *body = [UNMutableNotificationContent new];
            body.title = alarm ? @"Сёма · Будильник" : @"Сёма · Напоминание";
            body.body = @"Откройте список задач Сёмы.";
            body.sound = UNNotificationSound.defaultSound;
            UNCalendarNotificationTrigger *trigger = [UNCalendarNotificationTrigger triggerWithDateMatchingComponents:when repeats:NO];
            [requests addObject:[UNNotificationRequest requestWithIdentifier:key content:body trigger:trigger]];
        }
        NSMutableArray *obsolete = [old mutableCopy];
        [obsolete removeObjectsInArray:keys];
        if (obsolete.count) [center removePendingNotificationRequestsWithIdentifiers:obsolete];
        [defaults setObject:keys forKey:prefix];
        for (UNNotificationRequest *request in requests) {
            [center addNotificationRequest:request withCompletionHandler:^(NSError *error) {
                if (error) NSLog(@"Сёма: не удалось запланировать уведомление (%ld)",(long)error.code);
            }];
        }
    }
}
