#import <AppKit/AppKit.h>

NSString *fp_update_text(NSString *en, NSString *ko);
NSString *fp_install_progress(void);
NSString *fp_image_digest(NSURL *file);
BOOL fp_valid_hash(id hash);
NSString *fp_install_location_error(void);
void fp_finish_install(int allow);
BOOL fp_install_pending(void);
void fp_prepare_install(NSURL *image, NSDictionary *release, void (^failure)(NSString *));
void fp_show_copies(NSAlert *alert);
void fp_stop_watch(void);
void fp_find_image(NSDictionary *release, BOOL watch, void (^found)(NSURL *));

static inline void fp_watch_release_changed(NSDictionary *previous, NSDictionary *next) {
    if (previous && ![previous[@"version"] isEqual:next[@"version"]]) fp_stop_watch();
}
