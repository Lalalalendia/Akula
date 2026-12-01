use super::*;
use super::super::super::mini;
use crate::ui::theme;
use masonry::{app::{RenderRoot,RenderRootOptions,RenderRootSignal,WindowSizePolicy},
    accesskit::{NodeId,Action as AccessAction},core::{NewWidget,Widget,WindowEvent,PointerButton,PointerButtonEvent,PointerEvent,PointerId,PointerInfo,PointerState,PointerType,PointerUpdate},
    dpi::{PhysicalPosition,PhysicalSize}};
use std::{rc::Rc,cell::RefCell};

pub(super) fn contract(){
    let _theme=theme::test_lock();
    for compact in [false,true]{
        let w=Arc::new(Witness::default());
        let mut c=start(w.clone(),None);
        w.playing.store(true,Ordering::Release);
        w.position.store(300_000_000,Ordering::Release);
        let token=approve(&mut c,0);
        let (card,mut ids)=if compact{
            let (card,ids)=mini::view(&c.model);(card,ids.inner)
        }else{layout::card(&c.model)};
        let slider=ids.seek.unwrap().0;
        let signals=Rc::new(RefCell::new(Vec::new()));let sink=signals.clone();
        let mut root=mount(card,move |signal|sink.borrow_mut().push(signal));
        assert!(root.focus_on(Some(slider)));
        let _=root.redraw();
        assert_eq!(root.focused_widget(),Some(slider));
        let now=Instant::now();
        c.set_foreground_live(true,now);
        let due=c.deadline().unwrap();
        let reads=w.statuses.load(Ordering::Acquire);
        // Postponing a passive read cannot submit or consume a command.
        if compact {
            let widget=root.get_widget(slider).unwrap();
            let rect=widget.ctx().window_transform().transform_rect_bbox(widget.ctx().content_box());
            let mouse=PointerInfo{pointer_id:Some(PointerId::PRIMARY),persistent_device_id:None,pointer_type:PointerType::Mouse};
            let mut state=PointerState{position:PhysicalPosition::new(rect.x0+rect.width()*0.25,rect.center().y),count:1,scale_factor:1.0,..PointerState::default()};
            root.handle_pointer_event(PointerEvent::Move(PointerUpdate{pointer:mouse,current:state.clone(),coalesced:vec![],predicted:vec![]}));
            state.buttons.insert(PointerButton::Primary);
            root.handle_pointer_event(PointerEvent::Down(PointerButtonEvent{pointer:mouse,button:Some(PointerButton::Primary),state:state.clone()}));
            assert_eq!(root.pointer_capture_target(),Some(slider));
            assert!(ids.pointer_busy(&root));
            c.defer_live(due);
            assert!(!c.poll(due));
            assert_eq!(root.pointer_capture_target(),Some(slider));
            state.buttons.remove(PointerButton::Primary);
            root.handle_pointer_event(PointerEvent::Up(PointerButtonEvent{pointer:mouse,button:Some(PointerButton::Primary),state}));
            assert!(signals.borrow().iter().any(|signal|matches!(signal,RenderRootSignal::Action(_,id) if *id==slider)));
        }else{c.defer_live(due);}
        assert!(!c.poll(due));assert!(c.model.pending.is_none());
        assert_eq!(w.statuses.load(Ordering::Acquire),reads);
        let due=c.deadline().unwrap();
        w.position.store(340_000_000,Ordering::Release);
        assert!(c.poll(due));assert!(c.model.pending.is_some());
        assert!(ids.patch(&mut root,&c.model));
        let (_,tree)=root.redraw();
        let id=NodeId::from(slider);
        let tree=tree.unwrap();
        let node=tree.nodes.iter().find(|(key,_)|*key==id).unwrap().1.clone();
        assert!(!node.supports_action(AccessAction::Increment));
        assert_eq!(root.focused_widget(),Some(slider));
        assert!(!c.action(Intent::Control(token,Control::SeekMs(20_000)),Instant::now()));
        let deadline=Instant::now()+Duration::from_secs(8);
        while c.model.pending.is_some(){
            assert!(Instant::now()<deadline);c.poll(c.deadline().unwrap());
            thread::sleep(Duration::from_millis(2));
        }
        assert!(ids.patch(&mut root,&c.model));
        let (_,tree)=root.redraw();
        let tree=tree.unwrap();
        let node=&tree.nodes.iter().find(|(key,_)|*key==id).unwrap().1;
        assert_eq!(node.numeric_value(),Some(34.0));
        assert!(node.supports_action(AccessAction::Increment));
        assert_eq!(root.focused_widget(),Some(slider));
        let targets:Vec<_>=ids.actions.iter().filter_map(|(_,a)|match a{
            Action::Worker(Intent::Control(_,Control::SeekMs(ms)))=>Some(*ms),_=>None,
        }).collect();
        assert_eq!(targets,vec![19_000,49_000]);
        assert_eq!(w.controls.load(Ordering::Acquire),0);
        // Structural changes must rebuild, not retarget an existing widget.
        let s=&mut c.model.selected.as_mut().unwrap().status;
        s.title="Different track".into();
        assert!(!ids.patch(&mut root,&c.model));
        c.model.selected=None;
        assert!(!ids.patch(&mut root,&c.model));
        c.set_foreground_live(false,Instant::now());
    }
}

fn mount<W:Widget>(card:NewWidget<W>,signal:impl FnMut(RenderRootSignal)+'static)->RenderRoot{
    let options=RenderRootOptions{
        default_properties:Arc::new(theme::default_properties()),
        use_system_fonts:true,size_policy:WindowSizePolicy::User,
        size:PhysicalSize::new(640,550),scale_factor:1.0,test_font:None,
    };
    let mut root=RenderRoot::new(card,signal,options);
    theme::register_fonts(&mut root);
    root.handle_window_event(WindowEvent::EnableAccessTree);
    let _=root.redraw();root
}
