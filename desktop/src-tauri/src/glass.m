#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>

// The transparent WKWebView remains frontmost for keyboard, pointer and accessibility.
@interface UnderleafBackdrop : NSView
@end

@implementation UnderleafBackdrop
- (NSView *)hitTest:(NSPoint)point { return nil; }
- (void)drawRect:(NSRect)rect {
    [NSColor.whiteColor setFill];
    NSRectFill(rect);
}
@end

static char backdropKey;

bool underleaf_glass(void *view, double width, const double frames[][5], size_t count) {
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 260000
    if (@available(macOS 26.0, *)) {
        NSView *web = (__bridge NSView *)view;
        if (!NSThread.isMainThread || !web.window || !web.superview) return false;
        UnderleafBackdrop *back = objc_getAssociatedObject(web, &backdropKey);
        @try {
            if (!count || NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency) {
                [back removeFromSuperview];
                objc_setAssociatedObject(web, &backdropKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
                return false;
            }
            if (!back) {
                back = [[UnderleafBackdrop alloc] initWithFrame:web.frame];
                back.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
                back.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
                [web.superview addSubview:back positioned:NSWindowBelow relativeTo:web];
                objc_setAssociatedObject(web, &backdropKey, back, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
            }
            // Anchor both views to the bottom of the content area. The web view
            // can extend under the title bar while the CSS viewport starts below it.
            NSRect content = [web.superview convertRect:web.window.contentLayoutRect fromView:nil];
            back.frame = NSIntersectionRect(web.frame, content);
            const CGFloat scale = NSWidth(back.bounds) / width;
            while (back.subviews.count > count) [back.subviews.lastObject removeFromSuperview];
            for (size_t i = 0; i < count; ++i) {
                const double *r = frames[i];
                NSRect rect = NSMakeRect(r[0]*scale, r[1]*scale, r[2]*scale, r[3]*scale);
                NSGlassEffectView *glass;
                if (i < back.subviews.count) {
                    glass = (NSGlassEffectView *)back.subviews[i];
                } else {
                    glass = [[NSGlassEffectView alloc] initWithFrame:rect];
                    glass.style = NSGlassEffectViewStyleRegular;
                    glass.tintColor = [NSColor colorWithSRGBRed:0.24 green:0.46 blue:0.37 alpha:0.15];
                    [back addSubview:glass];
                }
                if (!NSEqualRects(glass.frame, rect)) glass.frame = rect;
                CGFloat radius = r[4]*scale;
                if (glass.cornerRadius != radius) glass.cornerRadius = radius;
            }
            return true;
        } @catch (NSException *exception) {
            [back removeFromSuperview];
            objc_setAssociatedObject(web, &backdropKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        }
    }
#endif
    return false;
}
