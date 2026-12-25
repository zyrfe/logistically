use logistically_core::*; use logistically_land::{*, alignment::direction}; use std::time::Instant;
fn main(){ for end in 0..2 { for heavy in [false,true] { let mut world=World::new(1870,1870); world.rules=Rules::realistic(); world.rules.spoil_limit=1e9; world.company.funds=Money::dollars(5e6); world.work_by_gangs();
 let mut from=world.anchors()[end].anchor; let mut project=None;
 for _ in 0..6 { let a=world.anchors().into_iter().find(|a|a.anchor==from).unwrap(); let target=a.position+direction(a.heading)*900.0;
  let lifts:&[f32]=if heavy {&[2.0,-2.0,4.0,-4.0]} else {&[0.0,4.0,-4.0,8.0,-8.0,12.0,-12.0]};
  let mut c:Vec<_>=lifts.iter().filter_map(|l|world.propose(from,target,*l)).filter(|p|p.problems.is_empty()).collect(); c.sort_by(|a,b|a.crew_days.total_cmp(&b.crew_days));
  let Some(best)=(if heavy {c.pop()} else {c.into_iter().next()}) else {break}; let t=Instant::now(); let p=world.plan_proposal(project,&best).unwrap(); print!("plan {:.1}ms ",t.elapsed().as_secs_f64()*1e3); project=Some(p.project); from=p.built.end.unwrap(); }
 let g:Vec<_>=world.gangs().iter().map(|g|g.id).collect(); world.assign_gangs(project.unwrap(),&g);
 let t=Instant::now(); let e=world.estimate(project.unwrap(),&Steady::default()).unwrap(); 
 println!("\nend {end} heavy {heavy}: {:.0} m cost {} hours {:.0} days {:.1} in {:.1} ms\n {:?}\n {:?}\n {:?}",e.length,e.cost(),e.total.hours.total(),e.finishes.map_or(0.0,|f|(f-e.made).as_days()),t.elapsed().as_secs_f64()*1e3,e.total.costs,e.total.hours,e.pieces.iter().flat_map(|p|p.structures.clone()).collect::<Vec<_>>()); }}}
