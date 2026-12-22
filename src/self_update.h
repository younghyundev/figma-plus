#import <AppKit/AppKit.h>
#import "update_signature.h"

// Standalone tests define FP_UPDATE_DEFAULTS as an in-memory dictionary.
#ifndef FP_UPDATE_DEFAULTS
#define FP_UPDATE_DEFAULTS NSUserDefaults.standardUserDefaults
#endif

NSString *fp_update_text(NSString *en, NSString *ko);
NSString *fp_install_progress(void);
NSString *fp_image_digest(NSURL *file);
NSString *fp_descriptor_digest(int fd);
NSString *fp_install_location_error(void);
void fp_cancel_install(void);
void fp_exit_install(int replace);
NSString *fp_take_install_failure(void);
BOOL fp_install_pending(void);
void fp_prepare_install(NSURL *image, NSDictionary *release, void (^failure)(NSString *));
void fp_show_copies(NSAlert *alert);
void fp_stop_watch(void);
void fp_find_image(NSDictionary *release, BOOL watch, void (^found)(NSURL *));

static inline void fp_watch_release_changed(NSDictionary *previous, NSDictionary *next) {
    if (previous && ![previous[@"version"] isEqual:next[@"version"]]) fp_stop_watch();
}
