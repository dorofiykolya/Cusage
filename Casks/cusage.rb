cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.12"
  sha256 arm:   "feef7ddf8df9559b7807a1a5b7863c7c257ff2a1f8d71e20759dd2e77a73e7e4",
         intel: "727eb92b832fedcdc5bb47100c1e49e02eaad0430c17b371bcbac637866f37cc"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
