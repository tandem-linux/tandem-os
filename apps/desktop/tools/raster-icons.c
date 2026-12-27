/* Render the original SVGs once. Qt 5's SVG Tiny lacks masks and clipPath.
   cc tools/raster-icons.c -l:librsvg-2.so.2 -l:libcairo.so.2 -o raster-icons */
#include <stdio.h>
extern void *rsvg_handle_new_from_file(const char *, void *);
extern int rsvg_handle_render_cairo(void *, void *);
extern void *cairo_image_surface_create(int, int, int);
extern void *cairo_create(void *);
extern void cairo_scale(void *, double, double);
extern int cairo_surface_write_to_png(void *,const char *);
int main(int argc,char **argv){
    if(argc!=3)return 2;
    void *svg=rsvg_handle_new_from_file(argv[1],NULL);
    if(!svg)return 1;
    void *surface=cairo_image_surface_create(0,192,192);
    void *c=cairo_create(surface);cairo_scale(c,3,3);
    if(!rsvg_handle_render_cairo(svg,c))return 1;
    return cairo_surface_write_to_png(surface,argv[2]);
}
