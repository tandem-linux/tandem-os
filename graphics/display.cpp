// On-demand display for the dedicated local VM. No network or clipboard.
#include "frame.h"
#include "damage.h"
#include <QCoreApplication>
#include <QBuffer>
#include <QImage>
#include <QImageWriter>
#include <QRect>
#include <sys/mman.h>
#include <unistd.h>
#include <cstdio>
#include <cstring>
#include <cstdint>
#include <algorithm>

struct Capture {
    wl_display *d = nullptr;
    wl_shm *shm = nullptr;
    wl_output *output = nullptr;
    zwlr_screencopy_manager_v1 *manager = nullptr;
    wl_buffer *buffer = nullptr;
    void *pixels = MAP_FAILED;
    uint32_t w=0,h=0,stride=0,fmt=0;
    bool failed=false, ready=false, flip=false, first=true;
    QRect damage;
    FrameDamage changes;

    ~Capture(){
        if(buffer)wl_buffer_destroy(buffer);
        if(pixels!=MAP_FAILED)munmap(pixels,stride*h);
        if(d)wl_display_disconnect(d);
    }
    static void global(void *p,wl_registry *r,uint32_t id,const char *name,uint32_t v){
        auto &s=*static_cast<Capture*>(p);
        if(!strcmp(name,"wl_shm"))s.shm=(wl_shm*)wl_registry_bind(r,id,&wl_shm_interface,1);
        if(!strcmp(name,"wl_output")&&!s.output)s.output=(wl_output*)wl_registry_bind(r,id,&wl_output_interface,1);
        if(!strcmp(name,"zwlr_screencopy_manager_v1")&&v>=2)
            s.manager=(zwlr_screencopy_manager_v1*)wl_registry_bind(r,id,&zwlr_screencopy_manager_v1_interface,2);
    }
    static void offer(void *p,zwlr_screencopy_frame_v1 *f,uint32_t fmt,uint32_t w,uint32_t h,uint32_t stride){
        auto &s=*static_cast<Capture*>(p);
        s.failed=true;
        if(w<1||h<1||w>4096||h>4096||stride<w*4||stride>32768)return;
        if(fmt!=WL_SHM_FORMAT_XRGB8888 && fmt!=WL_SHM_FORMAT_ARGB8888 &&
           fmt!=WL_SHM_FORMAT_XBGR8888 && fmt!=WL_SHM_FORMAT_ABGR8888){
            fprintf(stderr,"Unsupported screen format %x\n",fmt);return;
        }
        if(!s.buffer || s.w!=w || s.h!=h || s.stride!=stride || s.fmt!=fmt){
            if(s.buffer){wl_buffer_destroy(s.buffer);s.buffer=nullptr;}
            if(s.pixels!=MAP_FAILED){munmap(s.pixels,s.h*s.stride);s.pixels=MAP_FAILED;}
            int fd=memfd_create("tandem-display",MFD_CLOEXEC);
            if(fd<0)return;
            if(ftruncate(fd,h*stride)<0){close(fd);return;}
            s.pixels=mmap(nullptr,h*stride,PROT_READ,MAP_SHARED,fd,0);
            if(s.pixels==MAP_FAILED){close(fd);return;}
            auto pool=wl_shm_create_pool(s.shm,fd,h*stride);
            close(fd);
            s.buffer=wl_shm_pool_create_buffer(pool,0,w,h,stride,fmt);
            wl_shm_pool_destroy(pool);
            s.fmt=fmt;s.w=w;s.h=h;s.stride=stride;s.first=true;
        }
        s.failed=false;
        if(s.first)zwlr_screencopy_frame_v1_copy(f,s.buffer);
        else zwlr_screencopy_frame_v1_copy_with_damage(f,s.buffer);
    }
    bool send(){
        QImage image(static_cast<const uchar*>(pixels),w,h,stride,
            (fmt==WL_SHM_FORMAT_XRGB8888||fmt==WL_SHM_FORMAT_ARGB8888)?QImage::Format_RGB32:QImage::Format_RGBX8888);
        if(flip)image=image.mirrored(false,true);
        const auto patches=changes.update(image, flip ? image.rect() : damage, first);
        for(const auto &area:patches)
            if(!encode(image,area))return false;
        first=false;
        return patches.isEmpty() || fflush(stdout)==0;
    }
    bool encode(const QImage &image,const QRect &area){
        QByteArray bytes;
        QBuffer out(&bytes);
        out.open(QIODevice::WriteOnly);
        QImageWriter encoder(&out,"jpeg");
        encoder.setQuality(90);
        if(!encoder.write(area==image.rect()?image:image.copy(area)))return false;
        const uint32_t header[]={uint32_t(bytes.size()),w,h,uint32_t(area.x()),uint32_t(area.y())};
        return fwrite(header,1,sizeof(header),stdout)==sizeof(header) &&
               fwrite(bytes.constData(),1,bytes.size(),stdout)==size_t(bytes.size());
    }
    int run(){
        static const wl_registry_listener registry={global,[](void*,wl_registry*,uint32_t){}};
        static const zwlr_screencopy_frame_v1_listener frame={
            offer,
            [](void*p,auto*,uint32_t flags){static_cast<Capture*>(p)->flip=flags&ZWLR_SCREENCOPY_FRAME_V1_FLAGS_Y_INVERT;},
            [](void*p,auto*,uint32_t,uint32_t,uint32_t){static_cast<Capture*>(p)->ready=true;},
            [](void*p,auto*){static_cast<Capture*>(p)->failed=true;},
            [](void*p,auto*,uint32_t x,uint32_t y,uint32_t w,uint32_t h){
                static_cast<Capture*>(p)->damage|=QRect(x,y,w,h);
            },nullptr,nullptr};
        d=wl_display_connect(nullptr);
        if(!d)return 1;
        auto r=wl_display_get_registry(d);
        wl_registry_add_listener(r,&registry,this);
        if(wl_display_roundtrip(d)<0||!output||!manager||!shm)return 2;
        wl_registry_destroy(r);
        for(;;){
            ready=failed=flip=false;damage=QRect();
            auto f=zwlr_screencopy_manager_v1_capture_output(manager,0,output);
            zwlr_screencopy_frame_v1_add_listener(f,&frame,this);
            while(!ready&&!failed)if(wl_display_dispatch(d)<0)return 3;
            zwlr_screencopy_frame_v1_destroy(f);
            if(failed||!send())return 4;
        }
    }
};
int main(int argc,char **argv){
    QCoreApplication app(argc,argv);
    Capture cap;
    return cap.run();
}
