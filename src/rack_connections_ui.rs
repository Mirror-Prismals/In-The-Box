use super::*;
use crate::rack_modulation;
use mirror_rack_modulation as link;
use nih_plug::prelude::ParamSetter;

fn sources(slot: usize) -> Vec<(u32, String)> {
    if crate::rack::retired(slot%MODULES) {return Vec::new();}
    let slot=crate::rack::kind(slot%MODULES);
    if slot==AUDIOPINT_SLOT || slot==RETIRED_SLOT{return Vec::new();}
    let mut entries = Vec::new();
    if slot < 3 {
        entries.extend((0..4).map(|i|((link::MACRO+i)as u32,format!("Macro {}",i+1))));
        entries.extend((0..2).map(|i|((link::SEQ+i)as u32,format!("Seq {}",i+1))));
        entries.extend((0..4).map(|i| (i, format!("Envelope {}", i + 1))));
        entries.extend((0..4).map(|i| (link::LFO as u32 + i, format!("LFO {}", i + 1))));
        entries.extend((0..3).map(|i| {
            (
                link::OSC_AUDIO as u32 + i,
                format!("Oscillator {} audio", ['A', 'B', 'C'][i as usize]),
            )
        }));
    }
    if slot < 2 {
        for oscillator in 0..3 {
            for head in 0..2 {
                let n = oscillator * 2 + head;
                entries.push((
                    (link::HEAD_COLOR + n) as u32,
                    format!(
                        "Osc {} head {} color",
                        ['A', 'B', 'C'][oscillator],
                        ['A', 'B'][head]
                    ),
                ));
                for (channel, label) in ["red", "green", "blue"].into_iter().enumerate() {
                    entries.push((
                        (link::HEAD_RGB + n * 3 + channel) as u32,
                        format!(
                            "Osc {} head {} {label}",
                            ['A', 'B', 'C'][oscillator],
                            ['A', 'B'][head]
                        ),
                    ));
                }
            }
        }
        entries.push((link::INPUT_PITCH as u32, "Input pitch".into()));
    }
    entries.push((link::OUTPUT_AUDIO as u32, "Output audio".into()));
    if slot != HYACINTH_SLOT {
        entries.push((link::INPUT_AMPLITUDE as u32, "Input amplitude".into()));
    }
    if slot == SUMMER_SLOT {
        entries.push((link::ACTIVITY as u32, "Limiter reduction".into()));
    }
    if slot == STARRIED_SLOT {
        entries.extend(
            [
                "Quantum activity",
                "Relativistic activity",
                "Thermal activity",
                "Thermal energy",
                "Heat in",
                "Heat out",
                "Limiter attenuation",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, name)| ((link::ACTIVITY + i) as u32, name.into())),
        );
    }
    entries
}

pub(crate) fn targets(rack:&Rack,slot:usize)->Vec<(u32,String)>{let rack=rack.chain(slot/MODULES);let slot=slot%MODULES;match crate::rack::kind(slot){VST3_SLOT=>rack.vst3.slots[slot-vst3_host::FIRST].targets(),AUDIOPINT_SLOT=>Vec::new(),0|1=>rack.slot_controls(slot).rack_targets(),HYACINTH_SLOT=>rack.hyacinth_controls_at(slot).rack_targets(),SUMMER_SLOT=>rack.summer_controls_at(slot).rack_targets(),STARRIED_SLOT=>rack.starried_controls_at(slot).rack_targets(),_=>Vec::new()}}

pub fn draw(ctx: &egui::Context, state: &mut UiState, host: Option<&Arc<dyn GuiContext>>) {
    if state.overview {
        let mut open = true;
        egui::Window::new("Rack overview")
            .id(egui::Id::new("rack-all-modules"))
            .open(&mut open)
            .fixed_pos(ctx.content_rect().min + egui::vec2(12., 40.))
            .movable(false)
            .default_size(ctx.content_rect().size() - egui::vec2(24., 65.))
            .min_size(egui::vec2(520., 360.))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Drag a source arrow onto another module's glowing control.");
                    ui.add(egui::Slider::new(&mut state.overview_zoom, 0.18..=0.8).text("Zoom"));
                    if ui.button("Connections").clicked() {
                        state.connections_open = true;
                    }
                });
                if !state.connection_message.is_empty() {
                    ui.colored_label(CYAN, &state.connection_message);
                }
                egui::ScrollArea::both().show(ui, |ui| {
                    egui::Grid::new("rack-overview-grid")
                        .num_columns(2)
                        .spacing(egui::vec2(14., 14.))
                        .show(ui, |ui| {
                            let entries:Vec<_>=(0..2).flat_map(|chain|state.root.chain(chain).order().into_iter().take(SLOTS).enumerate().map(move |(position,slot)|(chain,position,slot))).collect();
                            for (chain_index,position,slot) in entries {
                                let chain=state.root.chain(chain_index);let global=chain.global(slot);let selected=state.rack.chain_index==chain_index;
                                let size = if selected {state.panels[slot].preferred_size()}else{state.alternate_panels[slot].preferred_size()};
                                let tile = egui::vec2(size[0], size[1]) * state.overview_zoom;
                                ui.allocate_ui_with_layout(
                                    tile + egui::vec2(0., 36.),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(global_name(&state.root,global));
                                            let (out, incoming) = state.root.links.connected(global);
                                            if out + incoming == 0 {
                                                ui.weak("↪ Self-contained");
                                            } else {
                                                ui.colored_label(
                                                    CYAN,
                                                    format!("↪ {out} out  ↩ {incoming} in"),
                                                );
                                            }
                                            if ui.small_button("Focus").clicked() {
                                                state.select_chain(chain_index);
                                                state.active = position;
                                                state.overview = false;
                                            }
                                        });
                                        if chain.enabled(slot) && crate::rack::kind(slot)!=AUDIOPINT_SLOT {
                                            ui.allocate_ui(tile, |ui| {
                                                module_panel(
                                                    ui,
                                                    if selected {&mut state.panels[slot]}else{&mut state.alternate_panels[slot]},
                                                    host,
                                                    global,
                                                    state.root.links.generations[global].value.value(),
                                                )
                                            });
                                        } else if ui
                                            .add_sized(tile, egui::Button::new("+ Add module"))
                                            .clicked()
                                        {
                                            state.select_chain(chain_index);
                                            state.active = position;
                                            state.browser = true;
                                            state.overview = false;
                                        }
                                    },
                                );
                                if position % 2 == 1 || position+1==SLOTS {
                                    ui.end_row();
                                }
                            }
                        });
                });
            });
        state.overview &= open;
    }
    if state.connections_open {
        let mut open = true;
        egui::Window::new("Rack connections")
            .id(egui::Id::new("rack-connections"))
            .open(&mut open).default_width(900.).resizable(true)
            .show(ctx, |ui| {
                ui.label("Control signals and audio taps can drive another module's modulation destinations.");
                ui.horizontal(|ui| {
                    if ui.button("Show all modules").clicked() { state.overview=true; }
                    if let Some(host) = host {
                        if ui.add_enabled((0..2*MODULES).filter(|slot|state.root.enabled_global(*slot)&&crate::rack::kind(*slot%MODULES)!=AUDIOPINT_SLOT).count()>=2 || (0..2*MODULES).any(|slot| state.root.enabled_global(slot) && rack_modulation::supports_local(slot)), egui::Button::new("Add connection")).clicked() {
                            let slots: Vec<_> = (0..2*MODULES).filter(|slot| state.root.enabled_global(*slot)&&crate::rack::kind(*slot%MODULES)!=AUDIOPINT_SLOT).collect();
                            if let Some(&source_slot) = slots.first() {
                                let target_slot = *slots.get(1).unwrap_or(&source_slot);
                                if let Some((target,_)) = targets(&state.root,target_slot).first() {
                                    let generations=state.rack.links.generations();
                                    state.rack.links.connect(&link::ui::ConnectionRequest {
                                        source_slot, source: sources(source_slot)[0].0, target_slot, target:*target,
                                        source_generation:generations[source_slot], target_generation:generations[target_slot],
                                    }, host.as_ref());
                                }
                            }
                        }
                    }
                });
                egui::ScrollArea::both().show(ui, |ui| {
                    egui::Grid::new("rack-connection-table").striped(true).spacing(egui::vec2(10.,8.)).show(ui, |ui| {
                        for name in ["From module", "Source", "To module", "Destination", "Depth", ""] { ui.label(name); }
                        ui.end_row();
                        for (index,row) in state.rack.links.routes.iter().enumerate().filter(|(_,row)|row.enabled.value()) {
                            let Some(host)=host else { break; };
                            let setter=ParamSetter::new(host.as_ref());
                            let mut source_slot=row.source_module.value() as usize;
                            let mut target_slot=row.target_module.value() as usize;
                                ui.push_id((index,"from"), |ui| module_choice(ui,"from",&state.root,&mut source_slot,Some(target_slot)));
                                if source_slot != row.source_module.value() as usize {
                                    rack_modulation::set(&setter,&row.enabled,false);
                                    rack_modulation::set(&setter,&row.source_module,source_slot as i32);
                                    rack_modulation::set(&setter,&row.source_generation,state.rack.links.generations()[source_slot] as i32);
                                    rack_modulation::set(&setter,&row.source,sources(source_slot)[0].0 as i32);
                                    rack_modulation::set(&setter,&row.enabled,true);
                                }
                                ui.push_id((index,"source"), |ui| key_choice(ui,"source", &sources(source_slot), &row.source,&setter));
                                ui.push_id((index,"to"), |ui| module_choice(ui,"to",&state.root,&mut target_slot,Some(source_slot)));
                                if target_slot != row.target_module.value() as usize {
                                    rack_modulation::set(&setter,&row.enabled,false);
                                    rack_modulation::set(&setter,&row.target_module,target_slot as i32);
                                    rack_modulation::set(&setter,&row.target_generation,state.rack.links.generations()[target_slot] as i32);
                                    if let Some((key,_))=targets(&state.root,target_slot).first() { rack_modulation::set(&setter,&row.target,*key as i32); }
                                    rack_modulation::set(&setter,&row.enabled,true);
                                }
                                ui.push_id((index,"target"), |ui| key_choice(ui,"target", &targets(&state.root,target_slot), &row.target,&setter));
                                let mut depth=row.depth.value();
                                if ui.add(egui::Slider::new(&mut depth,-1.0..=1.0).fixed_decimals(2)).changed() { rack_modulation::set(&setter,&row.depth,depth); }
                                if ui.small_button("Remove").clicked() { rack_modulation::set(&setter,&row.enabled,false); }
                            ui.end_row();
                        }
                    });
                });
            });
        state.connections_open = open;
    }
}

fn global_name(rack:&Rack,slot:usize)->String{
    let index=slot%MODULES;
    let chain=if slot<MODULES{"A"}else{"B"};
    if index>=vst3_host::FIRST{
        let c=rack.chain(slot/MODULES);
        let number=c.order().iter().position(|&s|s==index).unwrap()+1;
        let name=c.vst3.slots[index-vst3_host::FIRST].name();
        return format!("{chain}{number} / {name}");
    }
    format!("{chain} / {}",SLOT_NAMES[crate::rack::kind(index)])
}
fn module_choice(
    ui: &mut egui::Ui,
    id: &str,
    rack: &Rack,
    slot: &mut usize,
    exclude: Option<usize>,
) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(global_name(rack,*slot))
        .width(105.)
        .show_ui(ui, |ui| {
            for candidate in 0..2*MODULES {
                if rack.enabled_global(candidate) && crate::rack::kind(candidate%MODULES)!=AUDIOPINT_SLOT && (Some(candidate) != exclude || rack_modulation::supports_local(candidate)) {
                    ui.selectable_value(slot, candidate, global_name(rack,candidate));
                }
            }
        });
}
fn key_choice(
    ui: &mut egui::Ui,
    id: &str,
    entries: &[(u32, String)],
    param: &nih_plug::prelude::IntParam,
    setter: &ParamSetter<'_>,
) {
    let saved = param.value() as u32;
    let mut selected = saved;
    let label = entries
        .iter()
        .find(|(key, _)| *key == saved)
        .map_or("Unavailable", |(_, name)| name.as_str());
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(190.)
        .show_ui(ui, |ui| {
            for (key, name) in entries {
                ui.selectable_value(&mut selected, *key, name);
            }
        });
    if selected != saved {
        rack_modulation::set(setter, param, selected as i32);
    }
}
