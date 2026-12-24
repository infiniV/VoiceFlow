// Presses keys on a virtual keyboard inside a sandboxed Hyprland and prints what a global shortcut client receives.
// Event order per key copies a physical keyboard (Hyprland src/devices/Keyboard.cpp): key first, then modifiers.
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <poll.h>
#include <time.h>
#include <sys/mman.h>
#include <wayland-client.h>
#include <xkbcommon/xkbcommon.h>
#include "gs.h"
#include "vk.h"
#include "vh.h"
static struct wl_seat *seat; static struct hyprland_global_shortcuts_manager_v1 *gsm; static struct zwp_virtual_keyboard_manager_v1 *vkm;
static struct vicinae_hotkey_manager_v1 *vhm;
static struct wl_display *dpy; static struct zwp_virtual_keyboard_v1 *kb; static struct xkb_state *st;
static void pr(void *d, struct hyprland_global_shortcut_v1 *s, uint32_t a, uint32_t b, uint32_t c){ printf(" PRESSED"); fflush(stdout);}
static void rl(void *d, struct hyprland_global_shortcut_v1 *s, uint32_t a, uint32_t b, uint32_t c){ printf(" RELEASED"); fflush(stdout);}
static const struct hyprland_global_shortcut_v1_listener gl = {pr, rl};
static void hb(void*d,struct vicinae_hotkey_v1*h){printf(" [%s bound]\n",(char*)d);}
static void hd(void*d,struct vicinae_hotkey_v1*h,uint32_t r,const char*m){printf(" [%s denied %u: %s]\n",(char*)d,r,m);}
static void hr(void*d,struct vicinae_hotkey_v1*h,uint32_t r,const char*m){printf(" [%s revoked %u: %s]",(char*)d,r,m);}
static void hp(void*d,struct vicinae_hotkey_v1*h,uint32_t s,uint32_t t){printf(" hk-pressed"); fflush(stdout);}
static void hl(void*d,struct vicinae_hotkey_v1*h,uint32_t s,uint32_t t){printf(" hk-released"); fflush(stdout);}
static const struct vicinae_hotkey_v1_listener vl={.bound=hb,.denied=hd,.revoked=hr,.pressed=hp,.released=hl};
static void g(void *d, struct wl_registry *r, uint32_t n, const char *i, uint32_t v){
  if(!strcmp(i,"wl_seat")) seat=wl_registry_bind(r,n,&wl_seat_interface,1);
  if(!strcmp(i,"hyprland_global_shortcuts_manager_v1")) gsm=wl_registry_bind(r,n,&hyprland_global_shortcuts_manager_v1_interface,1);
  if(!strcmp(i,"vicinae_hotkey_manager_v1")) vhm=wl_registry_bind(r,n,&vicinae_hotkey_manager_v1_interface,1);
  if(!strcmp(i,"zwp_virtual_keyboard_manager_v1")) vkm=wl_registry_bind(r,n,&zwp_virtual_keyboard_manager_v1_interface,1);
}
static void gr(void*d,struct wl_registry*r,uint32_t n){}
static const struct wl_registry_listener rlx={g,gr};
static uint32_t now(){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1000+t.tv_nsec/1000000;}
static void settle(){ for(int i=0;i<4;i++){wl_display_roundtrip(dpy); usleep(20000);} }
static void key(uint32_t code,int down,const char*name){
  printf("  %-8s%s ->",name,down?"down":"up  "); fflush(stdout);
  zwp_virtual_keyboard_v1_key(kb,now(),code,down);
  xkb_state_update_key(st,code+8,down?XKB_KEY_DOWN:XKB_KEY_UP);
  zwp_virtual_keyboard_v1_modifiers(kb,xkb_state_serialize_mods(st,XKB_STATE_MODS_DEPRESSED),0,0,0);
  settle(); printf("\n");
}
#define CTRL 29
#define SUPER 125
#define F9 67
int main(){
  dpy=wl_display_connect(NULL); if(!dpy){puts("no display");return 1;}
  struct wl_registry*r=wl_display_get_registry(dpy); wl_registry_add_listener(r,&rlx,NULL); wl_display_roundtrip(dpy);
  if(!seat||!gsm||!vkm){printf("missing seat=%p gsm=%p vkm=%p\n",seat,gsm,vkm);return 1;}
  const char*names[]={"lua-same","lua-single","lua-supermask","lua-key","lua-key2"};
  for(int i=0;i<1;i++){}
  struct hyprland_global_shortcut_v1*s=hyprland_global_shortcuts_manager_v1_register_shortcut(gsm,"hold","io.github.infiniv.VoiceFlow","d","");
  hyprland_global_shortcut_v1_add_listener(s,&gl,NULL);
  if(getenv("VF_HOTKEY")&&vhm){ struct {uint32_t k,m;const char*n;} b[]={{0xffeb,2,"Ctrl+Super_L"},{0xffe3,8,"Super+Control_L"},{0xffc6,8,"Super+F9"}};
    for(int i=0;i<3;i++) vicinae_hotkey_v1_add_listener(vicinae_hotkey_manager_v1_bind(vhm,b[i].k,b[i].m,NULL,"io.github.infiniv.VoiceFlow","hold"),&vl,(void*)b[i].n); wl_display_roundtrip(dpy);}
  struct xkb_context*c=xkb_context_new(0); struct xkb_rule_names rn={.layout="us"};
  struct xkb_keymap*km=xkb_keymap_new_from_names(c,&rn,0); st=xkb_state_new(km);
  char*t=xkb_keymap_get_as_string(km,XKB_KEYMAP_FORMAT_TEXT_V1); size_t n=strlen(t)+1;
  int fd=memfd_create("km",0); if(write(fd,t,n)<0)return 1;
  kb=zwp_virtual_keyboard_manager_v1_create_virtual_keyboard(vkm,seat);
  zwp_virtual_keyboard_v1_keymap(kb,1,fd,n); settle();
  puts(" Ctrl+Super, Super released first"); key(CTRL,1,"Ctrl");key(SUPER,1,"Super");key(SUPER,0,"Super");key(CTRL,0,"Ctrl");
  puts(" Ctrl+Super, Ctrl released first"); key(CTRL,1,"Ctrl");key(SUPER,1,"Super");key(CTRL,0,"Ctrl");key(SUPER,0,"Super");
  puts(" Super then Ctrl"); key(SUPER,1,"Super");key(CTRL,1,"Ctrl");key(CTRL,0,"Ctrl");key(SUPER,0,"Super");
  puts(" Super+F9, F9 released first"); key(SUPER,1,"Super");key(F9,1,"F9");key(F9,0,"F9");key(SUPER,0,"Super");
  puts(" Super+F9, Super released first"); key(SUPER,1,"Super");key(F9,1,"F9");key(SUPER,0,"Super");key(F9,0,"F9");
  return 0;
}
