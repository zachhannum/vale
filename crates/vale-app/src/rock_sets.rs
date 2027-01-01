//! The sets of rock layers that a brush can lay: the ready sets of the app,
//! and the sets of the user in the project.

use vale_store::{Project, RockSetLayer, Uuid};
use vale_terrain::{
    READY_ROCK_SETS, ROCK_SET_LAYERS, ReadyRockSet, RockLayer, RockSet, StrataRock,
};

/// The set that a brush names. The project of a set of the user can be
/// closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RockSetRef {
    /// The set of the app with this ID.
    Ready(&'static str),
    User(Uuid),
}

impl Default for RockSetRef {
    fn default() -> RockSetRef {
        RockSetRef::Ready(READY_ROCK_SETS[0].id)
    }
}

impl RockSetRef {
    /// The text of the settings file.
    pub fn text(self) -> String {
        match self {
            RockSetRef::Ready(id) => format!("ready {id}"),
            RockSetRef::User(id) => format!("user {id}"),
        }
    }

    /// The set of the text of `text`.
    pub fn parse(text: &str) -> Option<RockSetRef> {
        match text.split_once(' ')? {
            ("ready", id) => {
                let ready = READY_ROCK_SETS.iter().find(|ready| ready.id == id)?;
                Some(RockSetRef::Ready(ready.id))
            }
            ("user", id) => Some(RockSetRef::User(id.parse().ok()?)),
            _ => None,
        }
    }

    /// This set, or the default if the project does not have it.
    pub fn known(self, project: &Project) -> RockSetRef {
        match self {
            RockSetRef::User(id) if project.rock_sets().iter().all(|set| set.id != id) => {
                RockSetRef::default()
            }
            set => set,
        }
    }
}

/// The names of the choices that are not a set.
pub const KEEP_ROCK: &str = "Keep rock";
pub const AUTOMATIC_ROCK: &str = "Automatic";

/// The value of the Rock setting of a brush.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RockChoice {
    /// The stroke lays no layers.
    Keep,
    /// The brush makes the layers.
    #[default]
    Automatic,
    Set(RockSetRef),
}

impl RockChoice {
    /// The text of the settings file.
    pub fn text(self) -> String {
        match self {
            RockChoice::Keep => "keep".to_owned(),
            RockChoice::Automatic => "automatic".to_owned(),
            RockChoice::Set(set) => set.text(),
        }
    }

    /// The choice of the text of `text`.
    pub fn parse(text: &str) -> Option<RockChoice> {
        match text {
            "keep" => Some(RockChoice::Keep),
            "automatic" => Some(RockChoice::Automatic),
            _ => RockSetRef::parse(text).map(RockChoice::Set),
        }
    }

    /// This choice, or `Automatic` if the project does not have its set.
    pub fn known(self, project: &Project) -> RockChoice {
        match self {
            RockChoice::Set(set) if set.known(project) != set => RockChoice::Automatic,
            choice => choice,
        }
    }

    pub fn name(self, project: &Project) -> &str {
        match self {
            RockChoice::Keep => KEEP_ROCK,
            RockChoice::Automatic => AUTOMATIC_ROCK,
            RockChoice::Set(set) => name(project, set),
        }
    }

    /// The set that a new set copies.
    pub fn set(self) -> RockSetRef {
        match self {
            RockChoice::Set(set) => set,
            _ => RockSetRef::default(),
        }
    }

    /// What a stroke of the uplift mode or the range mode does to the rock.
    pub fn strata(self, project: &Project) -> StrataRock {
        match self.known(project) {
            RockChoice::Keep => StrataRock::Keep,
            RockChoice::Automatic => StrataRock::Automatic,
            RockChoice::Set(set) => StrataRock::Set(resolve(project, set)),
        }
    }
}

fn ready(id: &str) -> &'static ReadyRockSet {
    let set = READY_ROCK_SETS.iter().find(|ready| ready.id == id);
    set.unwrap_or(&READY_ROCK_SETS[0])
}

/// The ready sets, and then the sets of the user.
pub fn all(project: &Project) -> Vec<RockSetRef> {
    let ready = READY_ROCK_SETS.iter().map(|set| RockSetRef::Ready(set.id));
    let user = project
        .rock_sets()
        .iter()
        .map(|set| RockSetRef::User(set.id));
    ready.chain(user).collect()
}

/// The name of a set, or of the default if the project does not have the set.
pub fn name(project: &Project, set: RockSetRef) -> &str {
    let user = |id| project.rock_sets().iter().find(|set| set.id == id);
    match set {
        RockSetRef::Ready(id) => ready(id).name,
        RockSetRef::User(id) => user(id).map_or(READY_ROCK_SETS[0].name, |set| &set.name),
    }
}

/// The layers of a set, or of the default if the project does not have the
/// set.
pub fn resolve(project: &Project, set: RockSetRef) -> RockSet {
    let user = |id| project.rock_sets().iter().find(|set| set.id == id);
    match set {
        RockSetRef::Ready(id) => ready(id).set,
        RockSetRef::User(id) => user(id)
            .and_then(|set| {
                let layer = |l: &RockSetLayer| RockLayer {
                    thickness_m: l.thickness_m,
                    hardness: l.hardness,
                };
                RockSet::new(&set.layers.iter().map(layer).collect::<Vec<_>>())
            })
            .unwrap_or_default(),
    }
}

/// Adds a set of the user with the layers of another set.
pub fn copy(project: &mut Project, set: RockSetRef) -> Uuid {
    let layer = |l: &RockLayer| RockSetLayer {
        thickness_m: l.thickness_m,
        hardness: l.hardness,
    };
    let layers = resolve(project, set).layers().iter().map(layer).collect();
    let name = name(project, set).to_owned();
    let mut reserved = vec![KEEP_ROCK, AUTOMATIC_ROCK];
    reserved.extend(READY_ROCK_SETS.map(|ready| ready.name));
    project.add_rock_set(&name, layers, &reserved)
}

/// Whether the set of the user can get this name.
pub fn name_is_free(project: &Project, id: Uuid, name: &str) -> bool {
    let name = name.trim();
    let mut others = all(project)
        .into_iter()
        .filter(|&s| s != RockSetRef::User(id));
    let taken = name.is_empty() || [KEEP_ROCK, AUTOMATIC_ROCK].contains(&name);
    !taken && others.all(|set| self::name(project, set) != name)
}

/// Adds a layer below the layer `at`: a soft layer below a hard one, and a
/// hard layer below a soft one. Returns its place.
pub fn add_layer(layers: &mut Vec<RockSetLayer>, at: usize) -> usize {
    let at = at.min(layers.len().saturating_sub(1));
    if layers.len() >= ROCK_SET_LAYERS {
        return at;
    }
    let hard = layers.get(at).is_some_and(|layer| layer.hardness > 0.5);
    let new = RockSetLayer {
        thickness_m: 400.0,
        hardness: if hard { 0.1 } else { 0.9 },
    };
    let place = (at + 1).min(layers.len());
    layers.insert(place, new);
    place
}

/// Adds a copy of a layer below it.
pub fn duplicate_layer(layers: &mut Vec<RockSetLayer>, at: usize) {
    if let Some(layer) = layers.get(at).copied()
        && layers.len() < ROCK_SET_LAYERS
    {
        layers.insert(at + 1, layer);
    }
}

/// Removes a layer. The only layer stays.
pub fn remove_layer(layers: &mut Vec<RockSetLayer>, at: usize) {
    if layers.len() > 1 && at < layers.len() {
        layers.remove(at);
    }
}

/// Moves a layer to another place.
pub fn move_layer(layers: &mut Vec<RockSetLayer>, from: usize, to: usize) {
    if from < layers.len() && to < layers.len() {
        let layer = layers.remove(from);
        layers.insert(to, layer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vale_store::World;

    #[test]
    fn a_set_that_the_project_does_not_have_is_the_default() {
        let project = Project::new(World::default());
        let gone = RockSetRef::User(Uuid::new_v4());
        assert_eq!(gone.known(&project), RockSetRef::default());
        assert_eq!(resolve(&project, gone), RockSet::default());
        assert_eq!(name(&project, gone), READY_ROCK_SETS[0].name);
    }

    #[test]
    fn a_copy_has_the_layers_of_its_set_and_its_own_name() {
        let mut project = Project::new(World::default());
        for ready in &READY_ROCK_SETS {
            let id = copy(&mut project, RockSetRef::Ready(ready.id));
            assert_eq!(resolve(&project, RockSetRef::User(id)), ready.set);
            assert_eq!(
                name(&project, RockSetRef::User(id)),
                format!("{} 2", ready.name)
            );
        }
        let ids: Vec<Uuid> = project.rock_sets().iter().map(|set| set.id).collect();
        assert!(name_is_free(&project, ids[0], "Ridges 2"));
        assert!(!name_is_free(&project, ids[1], "Ridges 2"));
        assert!(
            !name_is_free(&project, ids[0], " Ridges ") && !name_is_free(&project, ids[0], " ")
        );
    }

    #[test]
    fn the_layers_can_be_added_moved_and_removed() {
        let layer = |thickness_m, hardness| RockSetLayer {
            thickness_m,
            hardness,
        };
        let mut layers = vec![layer(200.0, 1.0)];
        remove_layer(&mut layers, 0);
        assert_eq!(layers.len(), 1);
        assert_eq!(add_layer(&mut layers, 0), 1);
        assert_eq!(layers, [layer(200.0, 1.0), layer(400.0, 0.1)]);
        move_layer(&mut layers, 0, 1);
        assert_eq!(layers, [layer(400.0, 0.1), layer(200.0, 1.0)]);
        remove_layer(&mut layers, 0);
        assert_eq!(layers, [layer(200.0, 1.0)]);
        duplicate_layer(&mut layers, 0);
        assert_eq!(layers, [layer(200.0, 1.0); 2]);
        for _ in 0..2 * ROCK_SET_LAYERS {
            add_layer(&mut layers, 0);
        }
        assert_eq!(layers.len(), ROCK_SET_LAYERS);
    }

    #[test]
    fn a_choice_of_a_set_that_is_gone_is_automatic() {
        let mut project = Project::new(World::default());
        let id = copy(&mut project, RockSetRef::Ready("hard-cap"));
        let choice = RockChoice::Set(RockSetRef::User(id));
        let set = resolve(&project, RockSetRef::Ready("hard-cap"));
        assert_eq!(choice.strata(&project), StrataRock::Set(set));
        project.remove_rock_set(id);
        assert_eq!(choice.strata(&project), StrataRock::Automatic);
        for choice in [RockChoice::Keep, RockChoice::Automatic, choice] {
            assert_eq!(RockChoice::parse(&choice.text()), Some(choice));
        }
    }

    #[test]
    fn the_text_of_a_set_gives_the_set() {
        for set in [
            RockSetRef::Ready("hard-cap"),
            RockSetRef::User(Uuid::new_v4()),
        ] {
            assert_eq!(RockSetRef::parse(&set.text()), Some(set));
        }
        assert_eq!(RockSetRef::parse("ready gone"), None);
    }
}
