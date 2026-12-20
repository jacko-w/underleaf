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

bool underleaf_glass(void *view, double width, const double groups[][2][5], size_t count) {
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
                NSGlassEffectContainerView *container;
                if (i < back.subviews.count) {
                    container = (NSGlassEffectContainerView *)back.subviews[i];
                } else {
                    container = [[NSGlassEffectContainerView alloc] initWithFrame:NSZeroRect];
                    container.contentView = [[NSView alloc] initWithFrame:NSZeroRect];
                    container.contentView.clipsToBounds = NO;
                    container.clipsToBounds = NO;
                    [back addSubview:container];
                }
                container.spacing = 14 * scale;
                const NSUInteger parts = groups[i][1][2] > 0 ? 2 : 1;
                NSRect rects[2];
                NSRect bounds = NSZeroRect;
                for (NSUInteger j = 0; j < parts; ++j) {
                    const double *r = groups[i][j];
                    rects[j] = NSMakeRect(r[0]*scale, r[1]*scale, r[2]*scale, r[3]*scale);
                    bounds = NSUnionRect(bounds, rects[j]);
                }
                container.frame = bounds;
                NSView *host = container.contentView;
                host.frame = container.bounds;
                if (host.subviews.count > parts) [host.subviews.lastObject removeFromSuperview];
                for (NSUInteger j = 0; j < parts; ++j) {
                    NSGlassEffectView *glass;
                    if (j < host.subviews.count) {
                        glass = (NSGlassEffectView *)host.subviews[j];
                    } else {
                        glass = [[NSGlassEffectView alloc] initWithFrame:NSZeroRect];
                        glass.style = NSGlassEffectViewStyleRegular;
                        // Match the #224f43 active icon at a lighter concentration.
                        glass.tintColor = [NSColor colorWithSRGBRed:0.133 green:0.310 blue:0.263 alpha:0.18];
                        [host addSubview:glass];
                    }
                    glass.frame = NSOffsetRect(rects[j], -NSMinX(bounds), -NSMinY(bounds));
                    glass.cornerRadius = groups[i][j][4]*scale;
                }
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
